import { WebTransport } from '@fails-components/webtransport';

async function runCase(target: string, path: string, action: (transport: WebTransport) => Promise<void>): Promise<void> {
  const url = new URL(path, target).toString();
  const transport = new WebTransport(url);
  await transport.ready;
  try {
    await action(transport);
  } finally {
    try {
      transport.close();
    } catch {}
  }
}

async function main() {
  const target = process.argv[2] || 'https://127.0.0.1:5008';
  console.log(`============================================================`);
  console.log(`          NODEJS WEBTRANSPORT TEST CLIENT`);
  console.log(`  Testing target: ${target}`);
  console.log(`============================================================`);

  // Case 1: Rejection of invalid path
  process.stdout.write("Case 1: Rejection of invalid path ... ");
  try {
    const transport = new WebTransport(new URL('/invalid_path_rejection', target).toString());
    await transport.ready;
    console.log("FAILED (expected error)");
  } catch {
    console.log("PASSED");
  }

  // Case 2: Connection and clean close
  process.stdout.write("Case 2: Connection and clean close ... ");
  try {
    await runCase(target, '/case/connection', async (transport) => {
      transport.close({ closeCode: 200, reason: 'clean-close-from-node' });
    });
    console.log("PASSED");
  } catch (e) {
    console.log(`FAILED (${e})`);
  }

  // Case 3: Bidirectional stream echo & FIN
  process.stdout.write("Case 3: Bidirectional stream echo & FIN ... ");
  try {
    await runCase(target, '/case/stream_echo', async (transport) => {
      const stream = await transport.createBidirectionalStream();
      const writer = stream.writable.getWriter();
      const reader = stream.readable.getReader();

      const payload = new TextEncoder().encode("hello stream from node");
      await writer.write(payload);
      await writer.close(); // sends FIN

      let received = new Uint8Array();
      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        if (value) {
          const temp = new Uint8Array(received.length + value.length);
          temp.set(received);
          temp.set(value, received.length);
          received = temp;
        }
      }

      const decoded = new TextDecoder().decode(received);
      if (decoded !== "hello stream from node") {
        throw new Error(`mismatch: ${decoded}`);
      }
    });
    console.log("PASSED");
  } catch (e) {
    console.log(`FAILED (${e})`);
  }

  // Case 4: Stream write and reset
  process.stdout.write("Case 4: Stream write and reset (RESET_STREAM) ... ");
  try {
    await runCase(target, '/case/stream_reset', async (transport) => {
      const stream = await transport.createBidirectionalStream();
      const writer = stream.writable.getWriter();
      await writer.write(new TextEncoder().encode("some partial data"));
      await writer.abort(99);
    });
    console.log("PASSED");
  } catch (e) {
    console.log(`FAILED (${e})`);
  }

  // Case 5: Unidirectional stream echo
  process.stdout.write("Case 5: Unidirectional stream echo ... ");
  try {
    await runCase(target, '/case/uni_echo', async (transport) => {
      const send = await transport.createUnidirectionalStream();
      const writer = send.getWriter();
      const payload = new TextEncoder().encode("hello uni from node");
      await writer.write(payload);
      await writer.close();

      const uniReader = transport.incomingUnidirectionalStreams.getReader();
      const { value: recvStream } = await uniReader.read();
      if (!recvStream) throw new Error("No incoming uni-stream");

      const reader = recvStream.getReader();
      let received = new Uint8Array();
      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        if (value) {
          const temp = new Uint8Array(received.length + value.length);
          temp.set(received);
          temp.set(value, received.length);
          received = temp;
        }
      }

      const decoded = new TextDecoder().decode(received);
      if (decoded !== "hello uni from node") {
        throw new Error(`mismatch: ${decoded}`);
      }
    });
    console.log("PASSED");
  } catch (e) {
    console.log(`FAILED (${e})`);
  }

  // Case 6: Datagram echo
  process.stdout.write("Case 6: Datagram echo ... ");
  try {
    await runCase(target, '/case/datagram_echo', async (transport) => {
      const writer = transport.datagrams.createWritable().getWriter();
      const reader = transport.datagrams.readable.getReader();

      const payload = new TextEncoder().encode("hello datagram from node");
      await writer.write(payload);

      const { value } = await reader.read();
      if (!value) throw new Error("No datagram received");

      const decoded = new TextDecoder().decode(value);
      if (decoded !== "hello datagram from node") {
        throw new Error(`mismatch: ${decoded}`);
      }
    });
    console.log("PASSED");
  } catch (e) {
    console.log(`FAILED (${e})`);
  }

  // Case 7: Max size datagram
  process.stdout.write("Case 7: Max size datagram (1200 bytes) ... ");
  try {
    await runCase(target, '/case/datagram_max_size', async (transport) => {
      const writer = transport.datagrams.createWritable().getWriter();
      const reader = transport.datagrams.readable.getReader();

      const payload = new Uint8Array(1200);
      payload.fill(0xAA);
      await writer.write(payload);

      const { value } = await reader.read();
      if (!value) throw new Error("No datagram received");
      if (value.length !== 1200) throw new Error(`Length mismatch: ${value.length}`);
    });
    console.log("PASSED");
  } catch (e) {
    console.log(`FAILED (${e})`);
  }

  // Case 8: Abrupt disconnection
  process.stdout.write("Case 8: Abrupt disconnection ... ");
  try {
    const url = new URL('/case/abrupt_close', target).toString();
    const transport = new WebTransport(url);
    await transport.ready;
    const stream = await transport.createBidirectionalStream();
    const writer = stream.writable.getWriter();
    await writer.write(new TextEncoder().encode("data-before-abrupt-drop"));
    // Close abruptly
    transport.close({ closeCode: 0, reason: 'abrupt' });
    console.log("PASSED");
  } catch (e) {
    console.log(`FAILED (${e})`);
  }

  // Case 9: Idle timeout
  process.stdout.write("Case 9: Idle timeout (network loss simulation) ... ");
  try {
    const url = new URL('/case/idle_timeout', target).toString();
    // In browser WebTransport, there is no direct knob to set QUIC idle timeout via options,
    // but the session will time out automatically if there is silence.
    const transport = new WebTransport(url);
    await transport.ready;

    // Sleep 4 seconds
    await new Promise((resolve) => setTimeout(resolve, 4000));

    try {
      await transport.createBidirectionalStream();
      console.log("FAILED (session is still alive after idle timeout)");
    } catch {
      console.log("PASSED");
    }
  } catch (e) {
    console.log(`FAILED (${e})`);
  }
}

main().catch(console.error);
