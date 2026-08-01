use anyhow::{Context, Result};
use client::WebTransportClient;
use std::sync::Arc;
use tokio::io::{stdin, AsyncBufReadExt, BufReader};

#[tokio::main]
async fn main() -> Result<()> {
    rustls::crypto::ring::default_provider().install_default().ok();

    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        anyhow::bail!("Usage: echo_client <url> [cert_hash_hex]");
    }

    let url = url::Url::parse(&args[1]).context("Invalid URL")?;
    let mut allowed_hashes = Vec::new();
    if args.len() >= 3 {
        let clean: String = args[2].chars().filter(|c| c.is_ascii_hexdigit()).collect();
        if let Ok(bytes) = parse_hex_hash(&clean) {
            allowed_hashes.push(bytes);
        }
    }

    let bypass_cert = allowed_hashes.is_empty();
    let client = WebTransportClient::new(bypass_cert, allowed_hashes)?;
    println!("Connecting to {}...", url);

    let session = Arc::new(client.connect(&url).await?);
    println!("WebTransport Session established!");

    let (mut send, mut recv) = session.open_bi().await?;
    println!("Opened bidirectional stream for echo.");

    // Task to read echo stream responses
    let read_task = tokio::spawn(async move {
        loop {
            match recv.read(4096).await {
                Ok(Some(bytes)) => {
                    println!("[Stream Echo]: {}", String::from_utf8_lossy(&bytes).trim());
                }
                Ok(None) => {
                    println!("Stream closed by server.");
                    break;
                }
                Err(e) => {
                    eprintln!("Stream read error: {:?}", e);
                    break;
                }
            }
        }
    });

    // Task to read datagram echo responses
    let s_dg = session.clone();
    tokio::spawn(async move {
        loop {
            match s_dg.recv_datagram().await {
                Ok(bytes) => {
                    println!("[Datagram Echo]: {}", String::from_utf8_lossy(&bytes).trim());
                }
                Err(e) => {
                    eprintln!("Datagram recv error: {:?}", e);
                    break;
                }
            }
        }
    });

    println!("------------------------------------------------------------");
    println!("Type messages and press Enter to send via stream.");
    println!("To send via datagram, start the message with '/dg '.");
    println!("------------------------------------------------------------");

    let mut stdin_reader = BufReader::new(stdin()).lines();
    while let Some(line) = stdin_reader.next_line().await? {
        if line.starts_with("/dg ") {
            let msg = &line[4..];
            if let Err(e) = session.send_datagram(bytes::Bytes::copy_from_slice(msg.as_bytes())).await {
                eprintln!("Failed to send datagram: {:?}", e);
            }
        } else {
            let msg = format!("{}\n", line);
            if let Err(e) = send.write_all(msg.as_bytes()).await {
                eprintln!("Failed to write to stream: {:?}", e);
                break;
            }
        }
    }

    let _ = send.finish();
    let _ = read_task.await;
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
