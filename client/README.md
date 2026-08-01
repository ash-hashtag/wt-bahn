# Client Abstractions Crate (`client`)

This crate provides clean, asynchronous client abstractions for WebTransport. It encapsulates low-level connection management, customized TLS certificate verification, and stream/datagram wrappers.

---

## Public API Overview

### `WebTransportClient`
Used to configure and initiate a WebTransport session:
```rust
use client::WebTransportClient;

// Connect with certificate verification bypassed or pinned to specific fingerprints
let client = WebTransportClient::builder()
    .with_cert_hashes(vec!["server_hash_here".to_string()]) // Optional pinning
    .build()?;

let session = client.connect("https://127.0.0.1:4433/echo").await?;
```

### `Session`
A thread-safe, cloneable wrapper around the active session offering:
*   `open_bi()`: Open a bidirectional stream.
*   `open_uni()`: Open an outgoing unidirectional stream.
*   `accept_bi()` / `accept_uni()`: Accept incoming streams from the server.
*   `send_datagram(Bytes)` / `recv_datagram()`: Send/receive unreliable datagrams.
*   `close(code, reason)`: Gracefully close the connection.

---

## Interactive Examples

### 1. Echo Chamber Client (`echo_client.rs`)
Allows interactive stdin input to send to `/echo` route:
```bash
cargo run --example echo_client https://127.0.0.1:4433/echo
```
*   **Standard input**: Transmitted via a bidirectional stream.
*   **Datagram input**: Prefix your message with `/dg ` (e.g. `/dg hello`) to transmit it as an unreliable datagram.

### 2. Chat Room Client (`chat_client.rs`)
Connects to the `/chat` route and launches an interactive chat session:
```bash
cargo run --example chat_client https://127.0.0.1:4433/chat
```
*   Type chat messages in terminal to broadcast to all other active chat clients.
*   Type `/quit` to close gracefully.
