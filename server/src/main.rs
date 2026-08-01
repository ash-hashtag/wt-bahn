use anyhow::{Context, Result};
use bytes::Bytes;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::{mpsc, Mutex};
use server::WebTransportServer;

struct ChatClient {
    sender: mpsc::UnboundedSender<Bytes>,
}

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
            let _ = client.sender.send(message.clone());
        }
    }
}

type SharedChatRoom = Arc<Mutex<ChatRoom>>;

#[tokio::main]
async fn main() -> Result<()> {
    rustls::crypto::ring::default_provider().install_default().ok();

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

    println!("Starting WebTransport Server on {}...", addr);
    let mut server = WebTransportServer::with_auto_cert(addr)?;
    
    println!("============================================================");
    println!("WebTransport Server listening on: {}", addr);
    println!("Certificate SHA-256 Fingerprint:");
    println!("  {}", server.cert_hash_sha256().unwrap_or("None"));
    println!("============================================================");

    let chat_room: SharedChatRoom = Arc::new(Mutex::new(ChatRoom::new()));

    while let Some(incoming) = server.accept().await {
        let path = incoming.path().to_string();
        let room = chat_room.clone();

        tokio::spawn(async move {
            match path.as_str() {
                "/echo" => {
                    println!("Accepting /echo session request");
                    match incoming.accept().await {
                        Ok(session) => {
                            if let Err(e) = handle_echo(session).await {
                                eprintln!("Echo session error: {:?}", e);
                            }
                        }
                        Err(e) => eprintln!("Failed to upgrade echo request: {:?}", e),
                    }
                }
                "/chat" => {
                    println!("Accepting /chat session request");
                    match incoming.accept().await {
                        Ok(session) => {
                            if let Err(e) = handle_chat(session, room).await {
                                eprintln!("Chat session error: {:?}", e);
                            }
                        }
                        Err(e) => eprintln!("Failed to upgrade chat request: {:?}", e),
                    }
                }
                _ => {
                    println!("Rejecting request for unknown path: {}", path);
                    let _ = incoming.reject(404).await;
                }
            }
        });
    }

    Ok(())
}

async fn handle_echo(session: server::Session) -> Result<()> {
    let session = Arc::new(session);
    
    // Bi-stream echo task
    let s_bi = session.clone();
    tokio::spawn(async move {
        while let Ok((mut send, mut recv)) = s_bi.accept_bi().await {
            tokio::spawn(async move {
                loop {
                    match recv.read(4096).await {
                        Ok(Some(bytes)) => {
                            if let Err(_) = send.write_all(&bytes).await {
                                break;
                            }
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
    });

    // Datagram echo task
    let s_dg = session.clone();
    tokio::spawn(async move {
        while let Ok(data) = s_dg.recv_datagram().await {
            let _ = s_dg.send_datagram(data).await;
        }
    });

    Ok(())
}

async fn handle_chat(session: server::Session, room: SharedChatRoom) -> Result<()> {
    let (mut send, mut recv) = session.accept_bi().await.context("Failed to accept chat bi-stream")?;
    
    let client_id = {
        let mut r = room.lock().await;
        let id = r.next_id;
        r.next_id += 1;
        id
    };

    let (tx, mut rx) = mpsc::unbounded_channel::<Bytes>();

    // Register client
    {
        let mut r = room.lock().await;
        r.clients.insert(client_id, ChatClient { sender: tx });
        r.broadcast(Bytes::from(format!("[System]: Client {} joined the chat\n", client_id)));
    }

    let writer_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if let Err(_) = send.write_all(&msg).await {
                break;
            }
        }
        let _ = send.finish();
    });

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

    {
        let mut r = room.lock().await;
        r.clients.remove(&client_id);
        r.broadcast(Bytes::from(format!("[System]: Client {} left the chat\n", client_id)));
    }

    let _ = writer_task.await;
    Ok(())
}
