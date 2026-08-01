import { Http3Server } from '@fails-components/webtransport';
import { readFileSync } from 'node:fs';

// Certs would normally be generated or loaded
let cert: any;
let privKey: any;
try {
  cert = readFileSync('./cert.pem');
  privKey = readFileSync('./key.pem');
} catch {
  // Mock data for compilation/example purposes
  cert = Buffer.from("mock cert");
  privKey = Buffer.from("mock key");
}

const h3Server = new Http3Server({
  port: 5010,
  host: '127.0.0.1',
  secret: 'changeit',
  cert,
  privKey
});

h3Server.startServer();
console.log("Node.js WebTransport Server started on port 5010");

async function handleSession(session: any, path: string) {
  await session.ready;
  try {
    if (path === '/case/connection') {
      // Keep session open until closed by client
      await session.closed;
    } else if (path === '/case/stream_echo') {
      const reader = session.incomingBidirectionalStreams.getReader();
      while (true) {
        const { value: bidiStream, done } = await reader.read();
        if (done) break;
        if (bidiStream) {
          (async () => {
            const streamReader = bidiStream.readable.getReader();
            const streamWriter = bidiStream.writable.getWriter();
            while (true) {
              const { value, done } = await streamReader.read();
              if (done) break;
              await streamWriter.write(value);
            }
            await streamWriter.close();
          })();
        }
      }
    } else if (path === '/case/stream_reset') {
      const reader = session.incomingBidirectionalStreams.getReader();
      while (true) {
        const { value: bidiStream, done } = await reader.read();
        if (done) break;
        if (bidiStream) {
          (async () => {
            const streamReader = bidiStream.readable.getReader();
            try {
              while (true) {
                const { done } = await streamReader.read();
                if (done) break;
              }
            } catch (e) {
              console.log("[Node Server] Stream reset detected:", e);
            }
          })();
        }
      }
    } else if (path === '/case/uni_echo') {
      const reader = session.incomingUnidirectionalStreams.getReader();
      while (true) {
        const { value: uniStream, done } = await reader.read();
        if (done) break;
        if (uniStream) {
          (async () => {
            const streamReader = uniStream.getReader();
            let buf = new Uint8Array();
            while (true) {
              const { value, done } = await streamReader.read();
              if (done) break;
              if (value) {
                const temp = new Uint8Array(buf.length + value.length);
                temp.set(buf);
                temp.set(value, buf.length);
                buf = temp;
              }
            }
            // Open a uni stream back and write data
            const outStream = await session.createUnidirectionalStream();
            const streamWriter = outStream.getWriter();
            await streamWriter.write(buf);
            await streamWriter.close();
          })();
        }
      }
    } else if (path === '/case/datagram_echo') {
      const reader = session.datagrams.readable.getReader();
      const writer = session.datagrams.createWritable().getWriter();
      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        if (value) {
          await writer.write(value);
        }
      }
    } else if (path === '/case/datagram_max_size') {
      const reader = session.datagrams.readable.getReader();
      const writer = session.datagrams.createWritable().getWriter();
      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        if (value) {
          console.log(`[Node Server] Received datagram of size ${value.length}`);
          await writer.write(value);
        }
      }
    } else if (path === '/case/abrupt_close') {
      const reader = session.incomingBidirectionalStreams.getReader();
      const { value: bidiStream } = await reader.read();
      if (bidiStream) {
        const streamReader = bidiStream.readable.getReader();
        try {
          while (true) {
            const { done } = await streamReader.read();
            if (done) break;
          }
        } catch (e) {
          console.log("[Node Server] Abrupt disconnect detected cleanly:", e);
        }
      }
    } else if (path === '/case/idle_timeout') {
      // Simply do nothing; the session will be dropped by idle timeout
      await session.closed;
    }
  } catch (err) {
    console.error(`Error in session handler for ${path}:`, err);
  }
}

const paths = [
  '/case/connection',
  '/case/stream_echo',
  '/case/stream_reset',
  '/case/uni_echo',
  '/case/datagram_echo',
  '/case/datagram_max_size',
  '/case/abrupt_close',
  '/case/idle_timeout'
];

for (const path of paths) {
  (async () => {
    try {
      const stream = h3Server.sessionStream(path);
      const reader = stream.getReader();
      while (true) {
        const { value: session, done } = await reader.read();
        if (done) break;
        if (session) {
          handleSession(session, path);
        }
      }
    } catch (e) {
      console.error(`Error handling session stream for ${path}:`, e);
    }
  })();
}
