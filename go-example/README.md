# Go WebTransport Cross-Language Example

This module implements a complete WebTransport client and server in Go using `quic-go/webtransport-go`. It acts as a cross-language validation target for the Rust test suite.

---

## Prerequisites
*   Go 1.21 or higher installed.

---

## Running the Server
The Go server listens on port `5009` and implements the test suite endpoints (`/case/connection`, `/case/stream_echo`, etc.):
```bash
go run server.go
```
On startup, it will print its listening address and the SHA-256 certificate fingerprint:
```text
Go WebTransport Server listening on: 127.0.0.1:5009
Certificate SHA-256 Fingerprint:
  5d:f6:94:a2:ea:86:11:35:ea:56:8f:51:30:d5:d3:75:eb:1b:c5:f6:b8:4b:0c:37:b5:99:41:cc:ac:ec:96:57
```

---

## Running the Client
The Go client executes the test cases sequentially against the given target:
```bash
go run client.go --target https://127.0.0.1:5009
```
*Note: This client requires both Datagrams and Stream Reset Partial Delivery to be enabled on the server handshake configuration to proceed.*
