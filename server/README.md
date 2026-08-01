# Server Abstractions Crate (`server`)

This crate provides clean, asynchronous server abstractions for WebTransport over HTTP/3. It encapsulates transport setup, session upgrades, routing paths, and automatic certificate generation.

---

## Public API Overview

### `WebTransportServer`
Configure, build, and run the server:
```rust
use server::WebTransportServer;

// Spawn server using a generated developer certificate
let server = WebTransportServer::builder()
    .with_auto_cert("127.0.0.1:4433".parse()?)
    .build()?;

println!("Certificate Fingerprint: {:?}", server.cert_hash());

// Start accepting incoming sessions
while let Some(incoming) = server.accept().await {
    let path = incoming.path().to_string();
    let session = incoming.accept().await?;
    
    // Process session based on path...
}
```

---

## Interactive Examples

### 1. Echo Chamber Server (`echo_server.rs`)
Listens for connections and echoes any stream data or datagrams back to the sender.
```bash
cargo run --example echo_server
```

### 2. Chat Room Server (`chat_server.rs`)
Maintains global participant state and broadcasts incoming stream chat lines to all connected clients.
```bash
cargo run --example chat_server
```
Clients will be assigned an incremental user ID on connection and notified when other users join or leave.
