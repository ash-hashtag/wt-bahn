package main

import (
	"bytes"
	"context"
	"crypto/tls"
	"flag"
	"fmt"
	"io"
	"log"
	"net/url"
	"time"

	"github.com/quic-go/quic-go"
	"github.com/quic-go/webtransport-go"
)

func runCase(target string, path string, action func(*webtransport.Session) error) error {
	u, err := url.Parse(target)
	if err != nil {
		return err
	}
	u.Path = path

	var d webtransport.Transport
	d.TLSClientConfig = &tls.Config{
		InsecureSkipVerify: true,
	}

	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()

	_, sess, err := d.Dial(ctx, u.String(), nil)
	if err != nil {
		return err
	}
	defer sess.CloseWithError(0, "")

	return action(sess)
}

func main() {
	target := flag.String("target", "https://127.0.0.1:5008", "Target testsuite server URL")
	flag.Parse()

	log.Printf("============================================================")
	log.Printf("          GO WEBTRANSPORT TEST CLIENT")
	log.Printf("  Testing target: %s", *target)
	log.Printf("============================================================")

	// 1. Rejection of invalid path
	fmt.Print("Case 1: Rejection of invalid path ... ")
	err := runCase(*target, "/invalid_path_rejection", func(sess *webtransport.Session) error {
		return nil
	})
	if err == nil {
		fmt.Println("FAILED (expected error but connection succeeded)")
	} else {
		fmt.Println("PASSED")
	}

	// 2. Connection and clean close
	fmt.Print("Case 2: Connection and clean close ... ")
	err = runCase(*target, "/case/connection", func(sess *webtransport.Session) error {
		return sess.CloseWithError(0, "clean-close-from-go")
	})
	if err != nil {
		fmt.Printf("FAILED (%v)\n", err)
	} else {
		fmt.Println("PASSED")
	}

	// 3. Bidirectional stream echo & FIN
	fmt.Print("Case 3: Bidirectional stream echo & FIN ... ")
	err = runCase(*target, "/case/stream_echo", func(sess *webtransport.Session) error {
		str, err := sess.OpenStreamSync(context.Background())
		if err != nil {
			return err
		}
		defer str.Close()

		payload := []byte("hello stream from go")
		if _, err := str.Write(payload); err != nil {
			return err
		}
		_ = str.Close() // Send FIN

		buf := make([]byte, 1024)
		n, err := io.ReadFull(str, buf[:len(payload)])
		if err != nil && err != io.EOF && err != io.ErrUnexpectedEOF {
			return err
		}

		if !bytes.Equal(buf[:n], payload) {
			return fmt.Errorf("mismatch: sent %q, got %q", payload, buf[:n])
		}
		return nil
	})
	if err != nil {
		fmt.Printf("FAILED (%v)\n", err)
	} else {
		fmt.Println("PASSED")
	}

	// 4. Stream write and reset (RESET_STREAM)
	fmt.Print("Case 4: Stream write and reset (RESET_STREAM) ... ")
	err = runCase(*target, "/case/stream_reset", func(sess *webtransport.Session) error {
		str, err := sess.OpenStreamSync(context.Background())
		if err != nil {
			return err
		}
		_, _ = str.Write([]byte("some partial data"))
		str.CancelWrite(99)
		time.Sleep(50 * time.Millisecond)
		return nil
	})
	if err != nil {
		fmt.Printf("FAILED (%v)\n", err)
	} else {
		fmt.Println("PASSED")
	}

	// 5. Unidirectional stream echo
	fmt.Print("Case 5: Unidirectional stream echo ... ")
	err = runCase(*target, "/case/uni_echo", func(sess *webtransport.Session) error {
		send, err := sess.OpenUniStreamSync(context.Background())
		if err != nil {
			return err
		}
		payload := []byte("hello uni from go")
		if _, err := send.Write(payload); err != nil {
			return err
		}
		_ = send.Close()

		recv, err := sess.AcceptUniStream(context.Background())
		if err != nil {
			return err
		}
		buf, err := io.ReadAll(recv)
		if err != nil {
			return err
		}

		if !bytes.Equal(buf, payload) {
			return fmt.Errorf("mismatch: sent %q, got %q", payload, buf)
		}
		return nil
	})
	if err != nil {
		fmt.Printf("FAILED (%v)\n", err)
	} else {
		fmt.Println("PASSED")
	}

	// 6. Datagram echo
	fmt.Print("Case 6: Datagram echo ... ")
	err = runCase(*target, "/case/datagram_echo", func(sess *webtransport.Session) error {
		payload := []byte("hello datagram from go")
		if err := sess.SendDatagram(payload); err != nil {
			return err
		}
		dg, err := sess.ReceiveDatagram(context.Background())
		if err != nil {
			return err
		}
		if !bytes.Equal(dg, payload) {
			return fmt.Errorf("mismatch: sent %q, got %q", payload, dg)
		}
		return nil
	})
	if err != nil {
		fmt.Printf("FAILED (%v)\n", err)
	} else {
		fmt.Println("PASSED")
	}

	// 7. Max size datagram (1200 bytes)
	fmt.Print("Case 7: Max size datagram (1200 bytes) ... ")
	err = runCase(*target, "/case/datagram_max_size", func(sess *webtransport.Session) error {
		payload := bytes.Repeat([]byte{0xAA}, 1200)
		if err := sess.SendDatagram(payload); err != nil {
			return err
		}
		dg, err := sess.ReceiveDatagram(context.Background())
		if err != nil {
			return err
		}
		if !bytes.Equal(dg, payload) {
			return fmt.Errorf("datagram content mismatch")
		}
		return nil
	})
	if err != nil {
		fmt.Printf("FAILED (%v)\n", err)
	} else {
		fmt.Println("PASSED")
	}

	// 8. Abrupt disconnection
	fmt.Print("Case 8: Abrupt disconnection ... ")
	err = runCase(*target, "/case/abrupt_close", func(sess *webtransport.Session) error {
		str, err := sess.OpenStreamSync(context.Background())
		if err != nil {
			return err
		}
		_, _ = str.Write([]byte("data-before-abrupt-drop"))
		// Close session abruptly instead of stream FIN or clean close
		_ = sess.CloseWithError(0, "abrupt")
		return nil
	})
	if err != nil {
		fmt.Printf("FAILED (%v)\n", err)
	} else {
		fmt.Println("PASSED")
	}

	// 9. Idle timeout
	fmt.Print("Case 9: Idle timeout (network loss simulation) ... ")
	u, err := url.Parse(*target)
	if err != nil {
		log.Fatal(err)
	}
	u.Path = "/case/idle_timeout"

	var d webtransport.Transport
	d.TLSClientConfig = &tls.Config{InsecureSkipVerify: true}
	// Configure idle timeout on the connection to be 2 seconds (negotiated down to 2s)
	d.QUICConfig = &quic.Config{
		MaxIdleTimeout:                  2 * time.Second,
		EnableDatagrams:                 true,
		EnableStreamResetPartialDelivery: true,
	}

	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()

	_, sess, err := d.Dial(ctx, u.String(), nil)
	if err != nil {
		fmt.Printf("FAILED (dial failed: %v)\n", err)
		return
	}

	// Sleep 4 seconds to trigger idle timeout
	time.Sleep(4 * time.Second)

	// Verify session is dead
	_, err = sess.OpenStream()
	if err == nil {
		fmt.Println("FAILED (session is still alive after idle timeout period)")
	} else {
		fmt.Println("PASSED")
	}
}
