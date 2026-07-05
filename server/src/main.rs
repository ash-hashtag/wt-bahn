use anyhow::{Context, Result};
use bytes::Bytes;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::{mpsc, Mutex};
use web_transport_quinn::ServerBuilder;

// Chat client definition
struct ChatClient {
    id: usize,
    sender: mpsc::UnboundedSender<Bytes>,
}

// Chat room definition
struct ChatRoom {
    next_id: usize,
    clients: HashMap<usize, ChatClient>,
}

impl ChatRoom {
    fn new() -> Self {
        Self {
            next_id: 1,
            clients: HashMap::new(),
        }
    }

    fn broadcast(&self, message: Bytes) {
        for client in self.clients.values() {
            // Ignore failure to send
            let _ = client.sender.send(message.clone());
        }
    }
}

type SharedChatRoom = Arc<Mutex<ChatRoom>>;

#[tokio::main]
async fn main() -> Result<()> {
    rustls::crypto::ring::default_provider()
        .install_default()
        .ok();

    // Parse arguments
    let mut addr: SocketAddr = "127.0.0.1:4433".parse().unwrap();
    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--addr" && i + 1 < args.len() {
            addr = args[i + 1].parse().context("Invalid socket address")?;
            i += 2;
        } else {
            println!("Usage: server [--addr <socket_address>] (default: 127.0.0.1:4433)");
            std::process::exit(1);
        }
    }

    // 1. Generate a self-signed certificate for local WebTransport
    println!("Generating self-signed certificate for localhost/127.0.0.1...");
    let subject_alt_names = vec!["localhost".to_string(), "127.0.0.1".to_string()];
    let certified_key = rcgen::generate_simple_self_signed(subject_alt_names)
        .context("Failed to generate self-signed cert")?;

    let cert_der = CertificateDer::from(certified_key.cert.der().to_vec());
    let key_der = PrivateKeyDer::Pkcs8(certified_key.key_pair.serialize_der().into());

    // 2. Compute SHA-256 fingerprint for debugging / browser connection
    let fingerprint = ring::digest::digest(&ring::digest::SHA256, cert_der.as_ref());
    let fingerprint_hex: String = fingerprint
        .as_ref()
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect::<Vec<_>>()
        .join(":");

    println!("============================================================");
    println!("WebTransport Server listening on: {}", addr);
    println!("Certificate SHA-256 Fingerprint:");
    println!("  {}", fingerprint_hex);
    println!("============================================================");

    // 3. Build WebTransport/Quinn server
    let builder = ServerBuilder::new().with_addr(addr);
    let mut server = builder
        .with_certificate(vec![cert_der], key_der)
        .context("Failed to initialize server config with certificate")?;

    // Create shared chat room state
    let chat_room: SharedChatRoom = Arc::new(Mutex::new(ChatRoom::new()));

    // Accept incoming WebTransport sessions
    while let Some(request) = server.accept().await {
        let path = request.url.path().to_string();
        let chat_room = chat_room.clone();

        tokio::spawn(async move {
            match path.as_str() {
                "/echo" => {
                    println!("Accepting /echo session request");
                    match request.ok().await {
                        Ok(session) => {
                            let wt_session = web_transport::Session::from(session);
                            if let Err(e) = handle_echo(wt_session).await {
                                eprintln!("Echo session error: {:?}", e);
                            }
                        }
                        Err(e) => eprintln!("Failed to upgrade echo request: {:?}", e),
                    }
                }
                "/chat" => {
                    println!("Accepting /chat session request");
                    match request.ok().await {
                        Ok(session) => {
                            let wt_session = web_transport::Session::from(session);
                            if let Err(e) = handle_chat(wt_session, chat_room).await {
                                eprintln!("Chat session error: {:?}", e);
                            }
                        }
                        Err(e) => eprintln!("Failed to upgrade chat request: {:?}", e),
                    }
                }
                _ => {
                    println!("Rejecting request for unknown path: {}", path);
                    let _ = request.reject(web_transport_quinn::http::StatusCode::NOT_FOUND).await;
                }
            }
        });
    }

    Ok(())
}

// Handler for Echo Mode
async fn handle_echo(session: web_transport::Session) -> Result<()> {
    println!("Echo session handler started.");
    loop {
        // Accept incoming bidirectional streams
        let (mut send, mut recv) = match session.accept_bi().await {
            Ok(streams) => streams,
            Err(_) => {
                println!("Echo session terminated.");
                break;
            }
        };

        println!("Accepted bidirectional stream for echo.");

        // Handle the stream in a separate task
        tokio::spawn(async move {
            loop {
                match recv.read(4096).await {
                    Ok(Some(bytes)) => {
                        let mut data = &bytes[..];
                        while !data.is_empty() {
                            match send.write(data).await {
                                Ok(0) => {
                                    println!("Echo send stream closed.");
                                    return;
                                }
                                Ok(n) => {
                                    data = &data[n..];
                                }
                                Err(e) => {
                                    eprintln!("Echo write error: {:?}", e);
                                    return;
                                }
                            }
                        }
                    }
                    Ok(None) => {
                        println!("Echo recv stream finished.");
                        break;
                    }
                    Err(e) => {
                        eprintln!("Echo read error: {:?}", e);
                        break;
                    }
                }
            }
        });
    }
    Ok(())
}

// Handler for Chat Mode
async fn handle_chat(session: web_transport::Session, room: SharedChatRoom) -> Result<()> {
    println!("Chat session handler started.");

    // Wait for the client to open a bidirectional stream (their chat channel)
    let (mut send, mut recv) = match session.accept_bi().await {
        Ok(streams) => streams,
        Err(_) => {
            println!("Chat session terminated before stream opened.");
            return Ok(());
        }
    };

    // Join the room and get a unique Client ID
    let client_id = {
        let mut r = room.lock().await;
        let id = r.next_id;
        r.next_id += 1;
        id
    };

    println!("Client {} joined the chat room.", client_id);

    // Setup message broadcast channel for this client
    let (tx, mut rx) = mpsc::unbounded_channel::<Bytes>();

    // Register client in the room
    {
        let mut r = room.lock().await;
        r.clients.insert(client_id, ChatClient {
            id: client_id,
            sender: tx,
        });
        r.broadcast(Bytes::from(format!("[Client {} has joined the chat]\n", client_id)));
    }

    // Spawn a writer task to receive messages from other clients and send to this client
    let writer_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            let mut data = &msg[..];
            while !data.is_empty() {
                match send.write(data).await {
                    Ok(0) => break,
                    Ok(n) => data = &data[n..],
                    Err(_) => break,
                }
            }
        }
        let _ = send.finish();
        println!("Chat writer task for Client {} finished.", client_id);
    });

    // Loop to read messages from this client and broadcast them to everyone
    loop {
        match recv.read(4096).await {
            Ok(Some(bytes)) => {
                if let Ok(text) = std::str::from_utf8(&bytes) {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        let formatted = format!("[Client {}]: {}\n", client_id, trimmed);
                        let r = room.lock().await;
                        r.broadcast(Bytes::from(formatted));
                    }
                }
            }
            Ok(None) => break,
            Err(_) => break,
        }
    }

    // Remove client from the room
    {
        let mut r = room.lock().await;
        r.clients.remove(&client_id);
        r.broadcast(Bytes::from(format!("[Client {} has left the chat]\n", client_id)));
    }

    println!("Client {} disconnected.", client_id);

    // Wait for the writer task to clean up
    let _ = writer_task.await;
    Ok(())
}
