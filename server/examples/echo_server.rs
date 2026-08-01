use anyhow::{Context, Result};
use std::net::SocketAddr;
use server::WebTransportServer;

#[tokio::main]
async fn main() -> Result<()> {
    rustls::crypto::ring::default_provider().install_default().ok();

    // Parse command line arguments for address
    let mut addr_str = "127.0.0.1:4433";
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && args[1] == "--addr" {
        addr_str = &args[2];
    }

    let addr: SocketAddr = addr_str.parse().context("Invalid socket address")?;
    println!("Starting Echo Server on {}...", addr);

    let mut server = WebTransportServer::with_auto_cert(addr)?;
    println!("============================================================");
    println!("WebTransport Echo Server listening on: {}", addr);
    println!("Certificate SHA-256 Fingerprint:");
    println!("  {}", server.cert_hash_sha256().unwrap_or("None"));
    println!("============================================================");

    while let Some(incoming) = server.accept().await {
        let path = incoming.path().to_string();
        if path != "/echo" {
            println!("Rejecting connection to invalid path: {}", path);
            let _ = incoming.reject(404).await;
            continue;
        }

        println!("Accepting connection from {} to {}", incoming.remote_addr(), path);
        let session = match incoming.accept().await {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Failed to accept session: {:?}", e);
                continue;
            }
        };

        let session = std::sync::Arc::new(session);
        
        // Spawn bi-stream echo handler
        let s_bi = session.clone();
        tokio::spawn(async move {
            loop {
                match s_bi.accept_bi().await {
                    Ok((mut send, mut recv)) => {
                        println!("Accepted bidirectional stream for echo.");
                        tokio::spawn(async move {
                            loop {
                                match recv.read(4096).await {
                                    Ok(Some(bytes)) => {
                                        if let Err(e) = send.write_all(&bytes).await {
                                            eprintln!("Echo write error: {:?}", e);
                                            break;
                                        }
                                    }
                                    Ok(None) => {
                                        println!("Recv stream finished (FIN received).");
                                        let _ = send.finish();
                                        break;
                                    }
                                    Err(e) => {
                                        eprintln!("Recv stream error: {:?}", e);
                                        break;
                                    }
                                }
                            }
                        });
                    }
                    Err(_) => {
                        break;
                    }
                }
            }
        });

        // Spawn datagram echo handler
        let s_dg = session.clone();
        tokio::spawn(async move {
            loop {
                match s_dg.recv_datagram().await {
                    Ok(data) => {
                        if let Err(e) = s_dg.send_datagram(data).await {
                            eprintln!("Failed to echo datagram: {:?}", e);
                            break;
                        }
                    }
                    Err(_) => {
                        break;
                    }
                }
            }
        });
    }

    Ok(())
}
