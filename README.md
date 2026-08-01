# wt-bahn (WebTransport Autobahn-equivalent Test Suite & Abstractions)

`wt-bahn` is an async, language-agnostic test suite and abstract interface ecosystem for WebTransport over HTTP/3. It serves two purposes:
1. **API Abstractions**: Provides clean, generic client/server abstract interfaces in Rust to implement robust async WebTransport applications.
2. **Autobahn-equivalent Test Suite**: Validates WebTransport implementations across different programming languages (Rust, Go, Node.js) against a suite of 9 connection, streaming, datagram, and error handling test cases.

---

## Workspace Structure

The project is structured into independent crates and example modules:

- **[`client/`](file:///home/ash/Projects/wt-bahn/client)** (Rust Crate): Abstract client wrapper, TLS cert hash verifier, and interactive client examples.
- **[`server/`](file:///home/ash/Projects/wt-bahn/server)** (Rust Crate): Abstract server router, automatic certificate pinning, and interactive server examples.
- **[`testsuite/`](file:///home/ash/Projects/wt-bahn/testsuite)** (Rust Crate): The Autobahn-like test suite that can run in client mode (to test any server) or server mode (to test any client).
- **[`go-example/`](file:///home/ash/Projects/wt-bahn/go-example)** (Go Module): Cross-language test compliance example in Go (`quic-go/webtransport-go`).
- **[`node-example/`](file:///home/ash/Projects/wt-bahn/node-example)** (Node.js/TypeScript Module): Cross-language W3C API design compliance example in TypeScript (`@fails-components/webtransport`).

---

## Quick Start: Testing & Running

### 1. Rust Interactive Examples
Run the echo chamber server and client:
```bash
# Start the Echo server (Rust)
cargo run --example echo_server

# Run the Echo client (Rust)
cargo run --example echo_client https://127.0.0.1:4433/echo
```

Run the chat room server and client:
```bash
# Start the Chat broadcast server (Rust)
cargo run --example chat_server

# Run the Chat client (Rust)
cargo run --example chat_client https://127.0.0.1:4433/chat
```

### 2. Rust Self-Test Suite
Run the test suite against our own Rust server:
1. Start the main Rust server (listens on `127.0.0.1:4433`):
   ```bash
   cargo run -p server
   ```
2. Run the test suite against it:
   ```bash
   cargo run -p testsuite -- client https://127.0.0.1:4433
   ```

### 3. Go Cross-Language Testing
Run the Rust test suite client against the Go server:
1. Start the Go WebTransport server (listens on `127.0.0.1:5009`):
   ```bash
   cd go-example
   go run server.go
   ```
2. Run the Rust test suite client against it:
   ```bash
   cargo run -p testsuite -- client https://127.0.0.1:5009
   ```

Run the Go WebTransport client against the Go server:
```bash
cd go-example
go run client.go --target https://127.0.0.1:5009
```

### 4. Node.js/TypeScript Compilation
Type-check and compile the Node.js TypeScript client/server code:
```bash
cd node-example
npm install
npm run build
```

---

## Individual Component Guides

For detailed configuration, parameters, and testing guides on each section, refer to their respective READMEs:
*   [**`client/README.md`**](file:///home/ash/Projects/wt-bahn/client/README.md)
*   [**`server/README.md`**](file:///home/ash/Projects/wt-bahn/server/README.md)
*   [**`testsuite/README.md`**](file:///home/ash/Projects/wt-bahn/testsuite/README.md)
*   [**`go-example/README.md`**](file:///home/ash/Projects/wt-bahn/go-example/README.md)
*   [**`node-example/README.md`**](file:///home/ash/Projects/wt-bahn/node-example/README.md)
