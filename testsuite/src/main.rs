use anyhow::{Context, Result};
use bytes::Bytes;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

#[tokio::main]
async fn main() -> Result<()> {
    rustls::crypto::ring::default_provider().install_default().ok();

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
            let target_url = &args[2];
            let cert_hash = args.get(3).cloned();
            run_client_testsuite(target_url, cert_hash).await?;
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
    println!("  cargo run -p testsuite -- client <target_server_url> [cert_hash_hex]");
    println!("  cargo run -p testsuite -- server [--addr <address>]   (default: 127.0.0.1:5008)");
}

// ============================================================================
// CLIENT MODE: TEST AN EXTERNAL SERVER
// ============================================================================
async fn run_client_testsuite(target_url_str: &str, cert_hash: Option<String>) -> Result<()> {
    let base_url = url::Url::parse(target_url_str).context("Invalid target URL")?;
    println!("============================================================");
    println!("          WT-BAHN CLIENT TEST SUITE");
    println!("  Testing target: {}", target_url_str);
    println!("============================================================");

    let mut allowed_hashes = Vec::new();
    if let Some(hash) = cert_hash {
        let clean: String = hash.chars().filter(|c| c.is_ascii_hexdigit()).collect();
        if let Ok(bytes) = parse_hex_hash(&clean) {
            allowed_hashes.push(bytes);
        }
    }
    let bypass_cert = allowed_hashes.is_empty();

    let client = Arc::new(client::WebTransportClient::new(bypass_cert, allowed_hashes)?);
    let mut results = Vec::new();

    // 1. Rejection of invalid path
    print!("Case 1: Rejection of invalid path ... ");
    match test_invalid_path(&client, &base_url).await {
        Ok(_) => { println!("PASSED"); results.push(("Rejection of invalid path", true, "".to_string())); }
        Err(e) => { println!("FAILED"); results.push(("Rejection of invalid path", false, format!("{:?}", e))); }
    }

    // 2. Connection and clean close
    print!("Case 2: Connection and clean close ... ");
    match test_connection_close(&client, &base_url).await {
        Ok(_) => { println!("PASSED"); results.push(("Connection and clean close", true, "".to_string())); }
        Err(e) => { println!("FAILED"); results.push(("Connection and clean close", false, format!("{:?}", e))); }
    }

    // 3. Bidirectional stream echo & clean close (FIN)
    print!("Case 3: Bidirectional stream echo & FIN ... ");
    match test_stream_echo(&client, &base_url).await {
        Ok(_) => { println!("PASSED"); results.push(("Bidirectional stream echo & FIN", true, "".to_string())); }
        Err(e) => { println!("FAILED"); results.push(("Bidirectional stream echo & FIN", false, format!("{:?}", e))); }
    }

    // 4. Stream write and reset (RESET_STREAM)
    print!("Case 4: Stream write and reset (RESET_STREAM) ... ");
    match test_stream_reset(&client, &base_url).await {
        Ok(_) => { println!("PASSED"); results.push(("Stream write and reset (RESET_STREAM)", true, "".to_string())); }
        Err(e) => { println!("FAILED"); results.push(("Stream write and reset (RESET_STREAM)", false, format!("{:?}", e))); }
    }

    // 5. Unidirectional stream echo
    print!("Case 5: Unidirectional stream echo ... ");
    match test_uni_echo(&client, &base_url).await {
        Ok(_) => { println!("PASSED"); results.push(("Unidirectional stream echo", true, "".to_string())); }
        Err(e) => { println!("FAILED"); results.push(("Unidirectional stream echo", false, format!("{:?}", e))); }
    }

    // 6. Datagram echo
    print!("Case 6: Datagram echo ... ");
    match test_datagram_echo(&client, &base_url).await {
        Ok(_) => { println!("PASSED"); results.push(("Datagram echo", true, "".to_string())); }
        Err(e) => { println!("FAILED"); results.push(("Datagram echo", false, format!("{:?}", e))); }
    }

    // 7. Max size datagram (1200 bytes)
    print!("Case 7: Max size datagram (1200 bytes) ... ");
    match test_datagram_max_size(&client, &base_url).await {
        Ok(_) => { println!("PASSED"); results.push(("Max size datagram (1200 bytes)", true, "".to_string())); }
        Err(e) => { println!("FAILED"); results.push(("Max size datagram (1200 bytes)", false, format!("{:?}", e))); }
    }

    // 8. Abrupt disconnection (drop session)
    print!("Case 8: Abrupt disconnection ... ");
    match test_abrupt_close(&client, &base_url).await {
        Ok(_) => { println!("PASSED"); results.push(("Abrupt disconnection", true, "".to_string())); }
        Err(e) => { println!("FAILED"); results.push(("Abrupt disconnection", false, format!("{:?}", e))); }
    }

    // 9. Idle timeout (network loss simulation)
    print!("Case 9: Idle timeout (network loss simulation) ... ");
    match test_idle_timeout(&client, &base_url).await {
        Ok(_) => { println!("PASSED"); results.push(("Idle timeout", true, "".to_string())); }
        Err(e) => { println!("FAILED"); results.push(("Idle timeout", false, format!("{:?}", e))); }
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

async fn test_invalid_path(client: &client::WebTransportClient, base_url: &url::Url) -> Result<()> {
    let mut url = base_url.clone();
    url.set_path("/invalid_path_rejection");
    match client.connect(&url).await {
        Ok(_) => anyhow::bail!("Expected handshake rejection for unknown path, but connection succeeded"),
        Err(_) => Ok(()), // Rejected as expected
    }
}

async fn test_connection_close(client: &client::WebTransportClient, base_url: &url::Url) -> Result<()> {
    let mut url = base_url.clone();
    url.set_path("/case/connection");
    let session = client.connect(&url).await?;
    session.close(200, "clean-close-test");
    tokio::time::sleep(Duration::from_millis(50)).await;
    Ok(())
}

async fn test_stream_echo(client: &client::WebTransportClient, base_url: &url::Url) -> Result<()> {
    let mut url = base_url.clone();
    url.set_path("/case/stream_echo");
    let session = client.connect(&url).await?;
    let (mut send, mut recv) = session.open_bi().await?;

    let payload = b"hello bidirectional stream echo";
    send.write_all(payload).await?;
    send.finish()?;

    let mut buf = Vec::new();
    loop {
        match recv.read(4096).await? {
            Some(bytes) => buf.extend_from_slice(&bytes),
            None => break, // FIN received
        }
    }

    if buf != payload {
        anyhow::bail!("Payload mismatch! Sent: {:?}, Got: {:?}", String::from_utf8_lossy(payload), String::from_utf8_lossy(&buf));
    }
    Ok(())
}

async fn test_stream_reset(client: &client::WebTransportClient, base_url: &url::Url) -> Result<()> {
    let mut url = base_url.clone();
    url.set_path("/case/stream_reset");
    let session = client.connect(&url).await?;
    let (mut send, mut _recv) = session.open_bi().await?;

    send.write(b"partial-data").await?;
    send.reset(99);

    tokio::time::sleep(Duration::from_millis(100)).await;
    Ok(())
}

async fn test_uni_echo(client: &client::WebTransportClient, base_url: &url::Url) -> Result<()> {
    let mut url = base_url.clone();
    url.set_path("/case/uni_echo");
    let session = client.connect(&url).await?;
    
    let mut send = session.open_uni().await?;
    let payload = b"unidirectional test payload";
    send.write_all(payload).await?;
    send.finish()?;

    // Expect the server to open a uni-stream back to us containing the same data
    let mut recv = session.accept_uni().await?;
    let mut buf = Vec::new();
    loop {
        match recv.read(4096).await? {
            Some(bytes) => buf.extend_from_slice(&bytes),
            None => break,
        }
    }

    if buf != payload {
        anyhow::bail!("Uni payload mismatch! Sent: {:?}, Got: {:?}", String::from_utf8_lossy(payload), String::from_utf8_lossy(&buf));
    }
    Ok(())
}

async fn test_datagram_echo(client: &client::WebTransportClient, base_url: &url::Url) -> Result<()> {
    let mut url = base_url.clone();
    url.set_path("/case/datagram_echo");
    let session = client.connect(&url).await?;

    let payload = Bytes::from_static(b"hello datagram echo");
    session.send_datagram(payload.clone()).await?;

    let recv = session.recv_datagram().await?;
    if recv != payload {
        anyhow::bail!("Datagram mismatch! Sent: {:?}, Got: {:?}", payload, recv);
    }
    Ok(())
}

async fn test_datagram_max_size(client: &client::WebTransportClient, base_url: &url::Url) -> Result<()> {
    let mut url = base_url.clone();
    url.set_path("/case/datagram_max_size");
    let session = client.connect(&url).await?;

    // 1200 bytes fits in standard QUIC MTU
    let payload = Bytes::from(vec![0xAA; 1200]);
    session.send_datagram(payload.clone()).await?;

    let recv = session.recv_datagram().await?;
    if recv != payload {
        anyhow::bail!("Max size datagram mismatch!");
    }
    Ok(())
}

async fn test_abrupt_close(client: &client::WebTransportClient, base_url: &url::Url) -> Result<()> {
    let mut url = base_url.clone();
    url.set_path("/case/abrupt_close");
    let session = client.connect(&url).await?;
    
    let (mut send, mut _recv) = session.open_bi().await?;
    send.write(b"data-before-abrupt-drop").await?;

    // Abruptly drop the session without calling close()
    drop(session);
    
    tokio::time::sleep(Duration::from_millis(100)).await;
    Ok(())
}

async fn test_idle_timeout(client: &client::WebTransportClient, base_url: &url::Url) -> Result<()> {
    let mut url = base_url.clone();
    url.set_path("/case/idle_timeout");
    let session = client.connect(&url).await?;

    // Sleep 6 seconds; since server doesn't send keepalive and has 5s max idle timeout, connection must time out.
    tokio::time::sleep(Duration::from_secs(6)).await;

    // Check that we can't open a stream anymore
    match session.open_bi().await {
        Ok(_) => anyhow::bail!("Expected session to time out and reject new stream, but it succeeded"),
        Err(_) => Ok(()), // Successfully timed out
    }
}

// ============================================================================
// SERVER MODE: WAITS FOR CONNECTIONS AND RUNS TEST SCHEMAS
// ============================================================================
async fn run_server_testsuite(addr_str: &str) -> Result<()> {
    let addr: SocketAddr = addr_str.parse().context("Invalid socket address")?;
    println!("Starting Server Test Suite on {}...", addr);

    let mut server = server::WebTransportServer::with_auto_cert(addr)?;
    println!("============================================================");
    println!("          WT-BAHN SERVER TEST SUITE ACTIVE");
    println!("  Waiting for test client connections on: {}", addr);
    println!("  Certificate SHA-256 Fingerprint:");
    println!("    {}", server.cert_hash_sha256().unwrap_or("None"));
    println!("============================================================");

    while let Some(incoming) = server.accept().await {
        let path = incoming.path().to_string();
        tokio::spawn(async move {
            match path.as_str() {
                "/case/connection" => {
                    println!("[Server Suite] Case 2: Connection & clean close");
                    if let Ok(session) = incoming.accept().await {
                        // Wait for client to close it
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        drop(session);
                    }
                }
                "/case/stream_echo" => {
                    println!("[Server Suite] Case 3: Bidirectional stream echo");
                    if let Ok(session) = incoming.accept().await {
                        while let Ok((mut send, mut recv)) = session.accept_bi().await {
                            tokio::spawn(async move {
                                loop {
                                    match recv.read(4096).await {
                                        Ok(Some(bytes)) => {
                                            let _ = send.write_all(&bytes).await;
                                        }
                                        Ok(None) => {
                                            let _ = send.finish();
                                            break;
                                        }
                                        Err(_) => break,
                                    }
                                }
                            });
                        }
                    }
                }
                "/case/stream_reset" => {
                    println!("[Server Suite] Case 4: Stream write and reset");
                    if let Ok(session) = incoming.accept().await {
                        if let Ok((mut _send, mut recv)) = session.accept_bi().await {
                            loop {
                                match recv.read(4096).await {
                                    Ok(Some(_)) => {}
                                    Ok(None) => {
                                        println!("[Server Suite] Case 4: Stream finished cleanly (unexpected, expected reset)");
                                        break;
                                    }
                                    Err(e) => {
                                        println!("[Server Suite] Case 4: Stream reset successfully detected: {:?}", e);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
                "/case/uni_echo" => {
                    println!("[Server Suite] Case 5: Unidirectional stream echo");
                    if let Ok(session) = incoming.accept().await {
                        let session = Arc::new(session);
                        let s_clone = session.clone();
                        tokio::spawn(async move {
                            while let Ok(mut recv) = s_clone.accept_uni().await {
                                let s_inner = s_clone.clone();
                                tokio::spawn(async move {
                                    let mut buf = Vec::new();
                                    loop {
                                        match recv.read(4096).await {
                                            Ok(Some(bytes)) => buf.extend_from_slice(&bytes),
                                            Ok(None) => break,
                                            Err(_) => return,
                                        }
                                    }
                                    // Open uni-stream and write data back
                                    if let Ok(mut send) = s_inner.open_uni().await {
                                        let _ = send.write_all(&buf).await;
                                        let _ = send.finish();
                                    }
                                });
                            }
                        });
                    }
                }
                "/case/datagram_echo" => {
                    println!("[Server Suite] Case 6: Datagram echo");
                    if let Ok(session) = incoming.accept().await {
                        while let Ok(dg) = session.recv_datagram().await {
                            let _ = session.send_datagram(dg).await;
                        }
                    }
                }
                "/case/datagram_max_size" => {
                    println!("[Server Suite] Case 7: Max size datagram");
                    if let Ok(session) = incoming.accept().await {
                        while let Ok(dg) = session.recv_datagram().await {
                            println!("[Server Suite] Case 7: Received datagram size {}", dg.len());
                            let _ = session.send_datagram(dg).await;
                        }
                    }
                }
                "/case/abrupt_close" => {
                    println!("[Server Suite] Case 8: Abrupt disconnection");
                    if let Ok(session) = incoming.accept().await {
                        if let Ok((mut _send, mut recv)) = session.accept_bi().await {
                            loop {
                                match recv.read(4096).await {
                                    Ok(Some(b)) => {
                                        println!("[Server Suite] Case 8: Read bytes: {:?}", b);
                                    }
                                    Ok(None) => {
                                        println!("[Server Suite] Case 8: Clean EOF (unexpected)");
                                        break;
                                    }
                                    Err(e) => {
                                        println!("[Server Suite] Case 8: Abrupt disconnect detected cleanly: {:?}", e);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
                "/case/idle_timeout" => {
                    println!("[Server Suite] Case 9: Idle timeout (network loss simulation)");
                    if let Ok(_session) = incoming.accept().await {
                        // Accept and sleep. Do not send any data, wait for client/server connection timeout.
                        tokio::time::sleep(Duration::from_secs(8)).await;
                        println!("[Server Suite] Case 9: Sleep finished, session should have timed out.");
                    }
                }
                _ => {
                    println!("[Server Suite] Rejecting invalid path: {}", path);
                    let _ = incoming.reject(404).await;
                }
            }
        });
    }

    Ok(())
}

fn parse_hex_hash(s: &str) -> Result<Vec<u8>> {
    if s.len() % 2 != 0 {
        anyhow::bail!("Invalid hex length");
    }
    let mut bytes = Vec::new();
    for i in (0..s.len()).step_by(2) {
        let byte = u8::from_str_radix(&s[i..i+2], 16)?;
        bytes.push(byte);
    }
    Ok(bytes)
}
