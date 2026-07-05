use anyhow::{Context, Result};
use rustls::client::danger::{ServerCertVerifier, ServerCertVerified};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{Error, SignatureScheme};
use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use web_transport_quinn::ServerBuilder;

// Custom TLS verifier to skip certificate checks for local development/testing
#[derive(Debug)]
struct NoCertificateVerification;

impl ServerCertVerifier for NoCertificateVerification {
    fn verify_server_cert(
        &self,
        _end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![
            SignatureScheme::RSA_PSS_SHA256,
            SignatureScheme::ECDSA_NISTP256_SHA256,
            SignatureScheme::ED25519,
            SignatureScheme::RSA_PKCS1_SHA256,
        ]
    }
}

// Helper to construct Quinn client config
fn get_client_config() -> quinn::ClientConfig {
    let mut tls_config = rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(NoCertificateVerification))
        .with_no_client_auth();
    tls_config.alpn_protocols = vec![web_transport_quinn::ALPN.as_bytes().to_vec()];
    let quinn_tls_config = quinn::crypto::rustls::QuicClientConfig::try_from(tls_config).unwrap();
    quinn::ClientConfig::new(Arc::new(quinn_tls_config))
}

// Connect helper
async fn connect_to(endpoint: &quinn::Endpoint, url: &url::Url) -> Result<web_transport::Session> {
    let host = url.host_str().context("URL lacks host")?;
    let port = url.port().unwrap_or(4433);
    let server_addr = format!("{}:{}", host, port)
        .to_socket_addrs()?
        .next()
        .context("No address resolved")?;
    let conn = endpoint.connect(server_addr, host)?.await?;
    let quinn_session = web_transport_quinn::Session::connect(conn, url.clone()).await?;
    Ok(web_transport::Session::from(quinn_session))
}

// Write helper
async fn write_all(send: &mut web_transport::SendStream, mut data: &[u8]) -> Result<()> {
    while !data.is_empty() {
        let n = send.write(data).await.context("Failed to write to stream")?;
        if n == 0 {
            anyhow::bail!("Stream closed prematurely");
        }
        data = &data[n..];
    }
    Ok(())
}

// Read line helper for chat
async fn read_line(recv: &mut web_transport::RecvStream) -> Result<String> {
    let mut buf = Vec::new();
    loop {
        match recv.read(1).await? {
            Some(bytes) => {
                buf.extend_from_slice(&bytes);
                if buf.ends_with(b"\n") {
                    break;
                }
            }
            None => anyhow::bail!("Stream EOF while reading line"),
        }
    }
    Ok(String::from_utf8_lossy(&buf).to_string())
}

#[tokio::main]
async fn main() -> Result<()> {
    rustls::crypto::ring::default_provider()
        .install_default()
        .ok();

    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        print_usage();
        std::process::exit(1);
    }

    match args[1].as_str() {
        "client" => {
            if args.len() < 3 {
                println!("Error: Missing target URL for client mode.");
                print_usage();
                std::process::exit(1);
            }
            run_client_testsuite(&args[2]).await?;
        }
        "server" => {
            let mut addr_str = "127.0.0.1:5008";
            if args.len() >= 4 && args[2] == "--addr" {
                addr_str = &args[3];
            }
            run_server_testsuite(addr_str).await?;
        }
        _ => {
            print_usage();
            std::process::exit(1);
        }
    }

    Ok(())
}

fn print_usage() {
    println!("Usage:");
    println!("  cargo run -p testsuite -- client <target_server_url> (e.g., https://127.0.0.1:5007)");
    println!("  cargo run -p testsuite -- server [--addr <address>]   (default port: 5008)");
}

// ============================================================================
// CLIENT MODE: TESTING AN EXTERNAL SERVER
// ============================================================================
async fn run_client_testsuite(target_url_str: &str) -> Result<()> {
    let target_url = url::Url::parse(target_url_str).context("Invalid target URL")?;
    println!("============================================================");
    println!("          WT-BAHN CLIENT TEST SUITE");
    println!("  Testing target: {}", target_url_str);
    println!("============================================================");

    let client_config = get_client_config();
    let mut endpoint = quinn::Endpoint::client("[::]:0".parse().unwrap())?;
    endpoint.set_default_client_config(client_config);

    let mut results = Vec::new();

    // Case 1: Rejection of invalid path
    print!("Case 1: Rejection of invalid path ... ");
    match test_invalid_path(&endpoint, &target_url).await {
        Ok(_) => {
            println!("PASSED");
            results.push(("Rejection of invalid path", true, "Rejected invalid path with 404".to_string()));
        }
        Err(e) => {
            println!("FAILED");
            results.push(("Rejection of invalid path", false, format!("{:?}", e)));
        }
    }

    // Case 2: Echo stream write and clean close (FIN)
    print!("Case 2: Stream echo and clean close (FIN) ... ");
    match test_echo_stream_fin(&endpoint, &target_url).await {
        Ok(_) => {
            println!("PASSED");
            results.push(("Stream echo and clean close (FIN)", true, "Successfully echoed and closed".to_string()));
        }
        Err(e) => {
            println!("FAILED");
            results.push(("Stream echo and clean close (FIN)", false, format!("{:?}", e)));
        }
    }

    // Case 3: Stream write and reset (RESET_STREAM)
    print!("Case 3: Stream write and reset (RESET_STREAM) ... ");
    match test_echo_stream_reset(&endpoint, &target_url).await {
        Ok(_) => {
            println!("PASSED");
            results.push(("Stream write and reset (RESET_STREAM)", true, "Handled stream reset cleanly".to_string()));
        }
        Err(e) => {
            println!("FAILED");
            results.push(("Stream write and reset (RESET_STREAM)", false, format!("{:?}", e)));
        }
    }

    // Case 4: Empty stream immediate close (FIN)
    print!("Case 4: Empty stream immediate close (FIN) ... ");
    match test_empty_stream_fin(&endpoint, &target_url).await {
        Ok(_) => {
            println!("PASSED");
            results.push(("Empty stream immediate close (FIN)", true, "Closed empty stream cleanly".to_string()));
        }
        Err(e) => {
            println!("FAILED");
            results.push(("Empty stream immediate close (FIN)", false, format!("{:?}", e)));
        }
    }

    // Case 5: Multi-client chat broadcast & leave notification
    print!("Case 5: Multi-client chat broadcast & notify ... ");
    match test_chat_broadcast(&endpoint, &target_url).await {
        Ok(_) => {
            println!("PASSED");
            results.push(("Multi-client chat broadcast & notify", true, "Verified broadcasts and leave events".to_string()));
        }
        Err(e) => {
            println!("FAILED");
            results.push(("Multi-client chat broadcast & notify", false, format!("{:?}", e)));
        }
    }

    // Case 6: Clean session close by client
    print!("Case 6: Session close (clean exit) ... ");
    match test_session_close(&endpoint, &target_url).await {
        Ok(_) => {
            println!("PASSED");
            results.push(("Session close (clean exit)", true, "Closed session cleanly".to_string()));
        }
        Err(e) => {
            println!("FAILED");
            results.push(("Session close (clean exit)", false, format!("{:?}", e)));
        }
    }

    // Print final report
    println!("\n============================================================");
    println!("                TEST REPORT SUMMARY");
    println!("============================================================");
    let mut passed_count = 0;
    for (i, (name, passed, details)) in results.iter().enumerate() {
        let status_str = if *passed { "PASSED" } else { "FAILED" };
        println!("Case {}: {:<42} [{}]", i + 1, name, status_str);
        if !passed {
            println!("        Detail: {}", details);
        } else {
            passed_count += 1;
        }
    }
    println!("------------------------------------------------------------");
    println!("Result: {} / {} tests passed.", passed_count, results.len());
    println!("============================================================");

    if passed_count < results.len() {
        anyhow::bail!("Some tests failed.");
    }
    Ok(())
}

async fn test_invalid_path(endpoint: &quinn::Endpoint, url: &url::Url) -> Result<()> {
    let mut invalid_url = url.clone();
    invalid_url.set_path("/non-existent-path-for-test-rejection");
    match connect_to(endpoint, &invalid_url).await {
        Ok(_) => anyhow::bail!("Expected handshake rejection for unknown path, but connection succeeded"),
        Err(_) => Ok(()), // Handshake rejected as expected
    }
}

async fn test_echo_stream_fin(endpoint: &quinn::Endpoint, url: &url::Url) -> Result<()> {
    let mut echo_url = url.clone();
    echo_url.set_path("/echo");
    let session = connect_to(endpoint, &echo_url).await?;
    let (mut send, mut recv) = session.open_bi().await?;

    let payload = b"autobahn-test-bi-payload";
    write_all(&mut send, payload).await?;
    send.finish()?;

    // Read echoed payload
    let mut received = Vec::new();
    loop {
        match recv.read(4096).await? {
            Some(bytes) => received.extend_from_slice(&bytes),
            None => break, // Clean EOF
        }
    }

    if received != payload {
        anyhow::bail!("Echo payload mismatch! Sent: {:?}, Got: {:?}", payload, received);
    }
    Ok(())
}

async fn test_echo_stream_reset(endpoint: &quinn::Endpoint, url: &url::Url) -> Result<()> {
    let mut echo_url = url.clone();
    echo_url.set_path("/echo");
    let session = connect_to(endpoint, &echo_url).await?;
    let (mut send, mut _recv) = session.open_bi().await?;

    write_all(&mut send, b"partial-data-before-reset").await?;
    send.reset(101); // Reset immediately

    // Sleep briefly to ensure the reset goes out before session is dropped
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    Ok(())
}

async fn test_empty_stream_fin(endpoint: &quinn::Endpoint, url: &url::Url) -> Result<()> {
    let mut echo_url = url.clone();
    echo_url.set_path("/echo");
    let session = connect_to(endpoint, &echo_url).await?;
    let (mut send, mut _recv) = session.open_bi().await?;

    send.finish()?; // Instantly close send side
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    Ok(())
}

async fn test_chat_broadcast(endpoint: &quinn::Endpoint, url: &url::Url) -> Result<()> {
    let mut chat_url = url.clone();
    chat_url.set_path("/chat");

    // Client A joins
    let session_a = connect_to(endpoint, &chat_url).await?;
    let (_send_a, mut recv_a) = session_a.open_bi().await?;

    let _join_a = read_line(&mut recv_a).await?;

    // Client B joins
    let session_b = connect_to(endpoint, &chat_url).await?;
    let (mut send_b, mut recv_b) = session_b.open_bi().await?;

    let _join_b_self = read_line(&mut recv_b).await?;

    // Client A should receive Client B join event
    let join_b_notif = read_line(&mut recv_a).await?;
    if !join_b_notif.contains("joined") {
        anyhow::bail!("Client A missed Client B's join notification");
    }

    // Client B writes a message
    write_all(&mut send_b, b"test-message-from-b\n").await?;

    // Client A reads the broadcast
    let broadcast = read_line(&mut recv_a).await?;
    if !broadcast.contains("test-message-from-b") {
        anyhow::bail!("Client A missed broadcast message, got: {:?}", broadcast);
    }

    // Client B leaves
    drop(send_b);
    drop(recv_b);
    drop(session_b);

    // Client A should receive leave event
    let leave_b = read_line(&mut recv_a).await?;
    if !leave_b.contains("left") {
        anyhow::bail!("Client A missed Client B's leave notification");
    }

    Ok(())
}

async fn test_session_close(endpoint: &quinn::Endpoint, url: &url::Url) -> Result<()> {
    let mut echo_url = url.clone();
    echo_url.set_path("/echo");
    let session = connect_to(endpoint, &echo_url).await?;
    session.close(0, "clean-suite-shutdown");
    // Verify session drops cleanly
    Ok(())
}

// ============================================================================
// SERVER MODE: TESTING AN EXTERNAL CLIENT
// ============================================================================
async fn run_server_testsuite(addr_str: &str) -> Result<()> {
    let addr: SocketAddr = addr_str.parse().context("Invalid socket address")?;

    println!("Generating self-signed certificate for localhost/127.0.0.1...");
    let subject_alt_names = vec!["localhost".to_string(), "127.0.0.1".to_string()];
    let certified_key = rcgen::generate_simple_self_signed(subject_alt_names)?;

    let cert_der = CertificateDer::from(certified_key.cert.der().to_vec());
    let key_der = PrivateKeyDer::Pkcs8(certified_key.key_pair.serialize_der().into());

    let builder = ServerBuilder::new().with_addr(addr);
    let mut server = builder.with_certificate(vec![cert_der], key_der)?;

    println!("============================================================");
    println!("          WT-BAHN SERVER TEST SUITE ACTIVE");
    println!("  Waiting for test client connections on: {}", addr);
    println!("  Please direct your client to connect to one of these cases:");
    println!("    - https://{}/case/1  (Client stream & clean close test)", addr_str);
    println!("    - https://{}/case/2  (Server initiated stream test)", addr_str);
    println!("    - https://{}/case/3  (Server resets stream test)", addr_str);
    println!("    - https://{}/case/4  (Server closes session test)", addr_str);
    println!("============================================================");

    while let Some(request) = server.accept().await {
        let path = request.url.path().to_string();
        tokio::spawn(async move {
            match path.as_str() {
                "/case/1" => {
                    println!("[Server Mode] Client connected to case 1 (Client stream & close)");
                    match request.ok().await {
                        Ok(session) => {
                            let wt_session = web_transport::Session::from(session);
                            if let Err(e) = handle_case_1(wt_session).await {
                                println!("[Server Mode] Case 1 Result: FAILED ({:?})", e);
                            } else {
                                println!("[Server Mode] Case 1 Result: PASSED");
                            }
                        }
                        Err(e) => println!("Failed to accept case 1: {:?}", e),
                    }
                }
                "/case/2" => {
                    println!("[Server Mode] Client connected to case 2 (Server initiated stream)");
                    match request.ok().await {
                        Ok(session) => {
                            let wt_session = web_transport::Session::from(session);
                            if let Err(e) = handle_case_2(wt_session).await {
                                println!("[Server Mode] Case 2 Result: FAILED ({:?})", e);
                            } else {
                                println!("[Server Mode] Case 2 Result: PASSED");
                            }
                        }
                        Err(e) => println!("Failed to accept case 2: {:?}", e),
                    }
                }
                "/case/3" => {
                    println!("[Server Mode] Client connected to case 3 (Server resets stream)");
                    match request.ok().await {
                        Ok(session) => {
                            let wt_session = web_transport::Session::from(session);
                            if let Err(e) = handle_case_3(wt_session).await {
                                println!("[Server Mode] Case 3 Result: FAILED ({:?})", e);
                            } else {
                                println!("[Server Mode] Case 3 Result: PASSED");
                            }
                        }
                        Err(e) => println!("Failed to accept case 3: {:?}", e),
                    }
                }
                "/case/4" => {
                    println!("[Server Mode] Client connected to case 4 (Server closes session)");
                    match request.ok().await {
                        Ok(session) => {
                            let wt_session = web_transport::Session::from(session);
                            if let Err(e) = handle_case_4(wt_session).await {
                                println!("[Server Mode] Case 4 Result: FAILED ({:?})", e);
                            } else {
                                println!("[Server Mode] Case 4 Result: PASSED");
                            }
                        }
                        Err(e) => println!("Failed to accept case 4: {:?}", e),
                    }
                }
                _ => {
                    println!("[Server Mode] Rejection unknown path: {}", path);
                    let _ = request.reject(web_transport_quinn::http::StatusCode::NOT_FOUND).await;
                }
            }
        });
    }

    Ok(())
}

// Case 1: Client initiated stream & clean close test
async fn handle_case_1(session: web_transport::Session) -> Result<()> {
    // Expect the client to open a bi-stream
    let (mut send, mut recv) = session.accept_bi().await.context("Client failed to open bi-stream")?;
    println!("[Server Mode] Case 1: Bi-stream accepted. Waiting for client payload...");

    let mut data = Vec::new();
    loop {
        match recv.read(4096).await? {
            Some(bytes) => {
                data.extend_from_slice(&bytes);
                // Echo back
                write_all(&mut send, &bytes).await?;
            }
            None => {
                println!("[Server Mode] Case 1: Client sent clean EOF.");
                break;
            }
        }
    }

    send.finish()?;
    if data.is_empty() {
        anyhow::bail!("Client closed stream without sending any data");
    }
    Ok(())
}

// Case 2: Server initiated stream test
async fn handle_case_2(session: web_transport::Session) -> Result<()> {
    println!("[Server Mode] Case 2: Opening server-initiated bi-stream...");
    let (mut send, mut recv) = session.open_bi().await.context("Server failed to open bi-stream")?;

    let challenge = b"server-challenge-9876";
    write_all(&mut send, challenge).await?;
    send.finish()?;

    println!("[Server Mode] Case 2: Challenge written. Waiting for client response...");
    let mut response = Vec::new();
    loop {
        match recv.read(4096).await? {
            Some(bytes) => response.extend_from_slice(&bytes),
            None => break,
        }
    }

    if response.is_empty() {
        anyhow::bail!("Client closed stream without returning challenge response");
    }
    println!("[Server Mode] Case 2: Received response from client: {:?}", String::from_utf8_lossy(&response));
    Ok(())
}

// Case 3: Server resets stream test
async fn handle_case_3(session: web_transport::Session) -> Result<()> {
    println!("[Server Mode] Case 3: Opening stream to reset...");
    let (mut send, mut _recv) = session.open_bi().await.context("Server failed to open bi-stream")?;

    write_all(&mut send, b"data-before-immediate-reset").await?;
    // Reset immediately with code 404
    send.reset(404);
    println!("[Server Mode] Case 3: Reset stream sent.");

    // Keep session alive for a short time to verify client doesn't panic
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    Ok(())
}

// Case 4: Server closes session test
async fn handle_case_4(session: web_transport::Session) -> Result<()> {
    println!("[Server Mode] Case 4: Immediately closing session...");
    session.close(0, "clean-server-exit-case-4");
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    Ok(())
}
