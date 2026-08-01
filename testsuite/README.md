# WebTransport compliance Test Suite (`testsuite`)

This crate implements an Autobahn-equivalent test suite designed to validate the compliance of any WebTransport client or server implementation across different programming languages.

---

## Test Cases

The test engine covers 9 distinct protocol compliance scenarios:
1.  **`/invalid_path` Handshake Rejection**: Server must reject invalid request paths with a clean handshake error.
2.  **`/case/connection` Clean Close**: Verifies graceful closing signals and status code propagation on both sides.
3.  **`/case/stream_echo` Bidi Stream Echo**: Validates correct bidirectional stream reading, writing, and FIN propagation.
4.  **`/case/stream_reset` Stream Abort**: Verifies that aborting / resetting a stream propagates the reset code cleanly.
5.  **`/case/uni_echo` Uni Stream Echo**: Validates unidirectional upload and download (client-initiated upload, server-initiated download).
6.  **`/case/datagram_echo` Unreliable Datagram**: Verifies unreliable datagram sending and receiving.
7.  **`/case/datagram_max_size` Max-Size Datagram**: Verifies MTU threshold handling for datagrams (1200 bytes).
8.  **`/case/abrupt_close` Abrupt Disconnection**: Drops session abruptly and checks that the peer recovers resources immediately without hanging.
9.  **`/case/idle_timeout` Idle Timeout**: Simulates network loss and validates that connection drops after the configured idle timeout period.

---

## Execution Modes

The suite can run in two modes:

### 1. Client Mode
Runs as a client to test any external WebTransport server.
```bash
cargo run -p testsuite -- client <target_url>
```
*Example (tests the Go server):*
```bash
cargo run -p testsuite -- client https://127.0.0.1:5009
```

### 2. Server Mode
Runs as a server to await test client connections on `/case/*` paths.
```bash
cargo run -p testsuite -- server --addr <bind_address>
```
*Example:*
```bash
cargo run -p testsuite -- server --addr 127.0.0.1:5008
```
This prints a certificate SHA-256 fingerprint that clients can use to bypass TLS verification.
