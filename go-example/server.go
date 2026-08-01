package main

import (
	"context"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/sha256"
	"crypto/tls"
	"crypto/x509"
	"crypto/x509/pkix"
	"encoding/pem"
	"fmt"
	"io"
	"log"
	"math/big"
	"net"
	"net/http"
	"time"

	"github.com/quic-go/quic-go/http3"
	"github.com/quic-go/webtransport-go"
)

// Generate self-signed certificate in memory
func generateSelfSignedCert() (tls.Certificate, string, error) {
	priv, err := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	if err != nil {
		return tls.Certificate{}, "", err
	}

	notBefore := time.Now()
	notAfter := notBefore.Add(365 * 24 * time.Hour)

	serialNumberLimit := new(big.Int).Lsh(big.NewInt(1), 128)
	serialNumber, err := rand.Int(rand.Reader, serialNumberLimit)
	if err != nil {
		return tls.Certificate{}, "", err
	}

	template := x509.Certificate{
		SerialNumber: serialNumber,
		Subject: pkix.Name{
			Organization: []string{"WebTransport Cross-Language Test"},
		},
		NotBefore:             notBefore,
		NotAfter:              notAfter,
		KeyUsage:              x509.KeyUsageKeyEncipherment | x509.KeyUsageDigitalSignature,
		ExtKeyUsage:           []x509.ExtKeyUsage{x509.ExtKeyUsageServerAuth},
		BasicConstraintsValid: true,
		DNSNames:              []string{"localhost"},
		IPAddresses:           []net.IP{net.ParseIP("127.0.0.1")},
	}

	derBytes, err := x509.CreateCertificate(rand.Reader, &template, &template, &priv.PublicKey, priv)
	if err != nil {
		return tls.Certificate{}, "", err
	}

	// Calculate SHA-256 fingerprint
	hash := sha256.Sum256(derBytes)
	var fingerprint string
	for i, b := range hash {
		if i > 0 {
			fingerprint += ":"
		}
		fingerprint += fmt.Sprintf("%02x", b)
	}

	privBytes, err := x509.MarshalECPrivateKey(priv)
	if err != nil {
		return tls.Certificate{}, "", err
	}

	certPEM := pem.EncodeToMemory(&pem.Block{Type: "CERTIFICATE", Bytes: derBytes})
	keyPEM := pem.EncodeToMemory(&pem.Block{Type: "EC PRIVATE KEY", Bytes: privBytes})

	cert, err := tls.X509KeyPair(certPEM, keyPEM)
	return cert, fingerprint, err
}

func main() {
	addr := "127.0.0.1:5009"
	cert, fingerprint, err := generateSelfSignedCert()
	if err != nil {
		log.Fatalf("failed to generate self-signed cert: %v", err)
	}

	log.Printf("============================================================")
	log.Printf("Go WebTransport Server listening on: %s", addr)
	log.Printf("Certificate SHA-256 Fingerprint:")
	log.Printf("  %s", fingerprint)
	log.Printf("============================================================")

	tlsConfig := &tls.Config{
		Certificates: []tls.Certificate{cert},
		NextProtos:   []string{"h3"},
	}

	s := &webtransport.Server{
		H3: &http3.Server{
			Addr:      addr,
			TLSConfig: tlsConfig,
		},
		CheckOrigin: func(r *http.Request) bool {
			return true
		},
	}

	// Case 2: Connection and clean close
	http.HandleFunc("/case/connection", func(w http.ResponseWriter, r *http.Request) {
		sess, err := s.Upgrade(w, r)
		if err != nil {
			log.Printf("Upgrade failed for /case/connection: %v", err)
			return
		}
		log.Printf("[Go Server] /case/connection accepted")
		// Just keep it alive until closed by peer
		<-r.Context().Done()
		sess.CloseWithError(0, "done")
	})

	// Case 3: Bidirectional stream echo
	http.HandleFunc("/case/stream_echo", func(w http.ResponseWriter, r *http.Request) {
		sess, err := s.Upgrade(w, r)
		if err != nil {
			log.Printf("Upgrade failed for /case/stream_echo: %v", err)
			return
		}
		log.Printf("[Go Server] /case/stream_echo accepted")
		go func() {
			for {
				str, err := sess.AcceptStream(context.Background())
				if err != nil {
					return
				}
				go func(stream *webtransport.Stream) {
					defer stream.Close()
					buf := make([]byte, 4096)
					for {
						n, err := stream.Read(buf)
						if n > 0 {
							_, _ = stream.Write(buf[:n])
						}
						if err != nil {
							break
						}
					}
				}(str)
			}
		}()
	})

	// Case 4: Stream write and reset
	http.HandleFunc("/case/stream_reset", func(w http.ResponseWriter, r *http.Request) {
		sess, err := s.Upgrade(w, r)
		if err != nil {
			log.Printf("Upgrade failed for /case/stream_reset: %v", err)
			return
		}
		log.Printf("[Go Server] /case/stream_reset accepted")
		go func() {
			str, err := sess.AcceptStream(context.Background())
			if err != nil {
				return
			}
			defer str.Close()
			buf := make([]byte, 4096)
			for {
				_, err := str.Read(buf)
				if err != nil {
					log.Printf("[Go Server] Stream read failed (expected reset): %v", err)
					break
				}
			}
		}()
	})

	// Case 5: Unidirectional stream echo
	http.HandleFunc("/case/uni_echo", func(w http.ResponseWriter, r *http.Request) {
		sess, err := s.Upgrade(w, r)
		if err != nil {
			log.Printf("Upgrade failed for /case/uni_echo: %v", err)
			return
		}
		log.Printf("[Go Server] /case/uni_echo accepted")
		go func() {
			for {
				ustr, err := sess.AcceptUniStream(context.Background())
				if err != nil {
					return
				}
				go func(recv *webtransport.ReceiveStream) {
					data, err := io.ReadAll(recv)
					if err != nil {
						return
					}
					// Open uni stream back
					send, err := sess.OpenUniStream()
					if err != nil {
						return
					}
					defer send.Close()
					_, _ = send.Write(data)
				}(ustr)
			}
		}()
	})

	// Case 6: Datagram echo
	http.HandleFunc("/case/datagram_echo", func(w http.ResponseWriter, r *http.Request) {
		sess, err := s.Upgrade(w, r)
		if err != nil {
			log.Printf("Upgrade failed for /case/datagram_echo: %v", err)
			return
		}
		log.Printf("[Go Server] /case/datagram_echo accepted")
		go func() {
			for {
				dg, err := sess.ReceiveDatagram(context.Background())
				if err != nil {
					return
				}
				_ = sess.SendDatagram(dg)
			}
		}()
	})

	// Case 7: Max size datagram
	http.HandleFunc("/case/datagram_max_size", func(w http.ResponseWriter, r *http.Request) {
		sess, err := s.Upgrade(w, r)
		if err != nil {
			log.Printf("Upgrade failed for /case/datagram_max_size: %v", err)
			return
		}
		log.Printf("[Go Server] /case/datagram_max_size accepted")
		go func() {
			for {
				dg, err := sess.ReceiveDatagram(context.Background())
				if err != nil {
					return
				}
				log.Printf("[Go Server] Received datagram size %d", len(dg))
				_ = sess.SendDatagram(dg)
			}
		}()
	})

	// Case 8: Abrupt disconnection
	http.HandleFunc("/case/abrupt_close", func(w http.ResponseWriter, r *http.Request) {
		sess, err := s.Upgrade(w, r)
		if err != nil {
			log.Printf("Upgrade failed for /case/abrupt_close: %v", err)
			return
		}
		log.Printf("[Go Server] /case/abrupt_close accepted")
		go func() {
			str, err := sess.AcceptStream(context.Background())
			if err != nil {
				return
			}
			buf := make([]byte, 4096)
			for {
				_, err := str.Read(buf)
				if err != nil {
					log.Printf("[Go Server] Abrupt disconnect detected cleanly: %v", err)
					break
				}
			}
		}()
	})

	// Case 9: Idle timeout
	http.HandleFunc("/case/idle_timeout", func(w http.ResponseWriter, r *http.Request) {
		_, err := s.Upgrade(w, r)
		if err != nil {
			log.Printf("Upgrade failed for /case/idle_timeout: %v", err)
			return
		}
		log.Printf("[Go Server] /case/idle_timeout accepted, doing nothing to let it timeout")
	})

	log.Fatal(s.ListenAndServe())
}
