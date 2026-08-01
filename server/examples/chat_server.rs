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

    let mut addr_str = "127.0.0.1:4433";
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && args[1] == "--addr" {
        addr_str = &args[2];
    }

    let addr: SocketAddr = addr_str.parse().context("Invalid socket address")?;
    println!("Starting Chat Server on {}...", addr);

    let mut server = WebTransportServer::with_auto_cert(addr)?;
    println!("============================================================");
    println!("WebTransport Chat Server listening on: {}", addr);
    println!("Certificate SHA-256 Fingerprint:");
    println!("  {}", server.cert_hash_sha256().unwrap_or("None"));
    println!("============================================================");

    let chat_room: SharedChatRoom = Arc::new(Mutex::new(ChatRoom::new()));

    while let Some(incoming) = server.accept().await {
        let path = incoming.path().to_string();
        if path != "/chat" {
            println!("Rejecting connection to invalid path: {}", path);
            let _ = incoming.reject(404).await;
            continue;
        }

        println!("Accepting /chat connection from {}", incoming.remote_addr());
        let session = match incoming.accept().await {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Failed to accept session: {:?}", e);
                continue;
            }
        };

        let room = chat_room.clone();
        tokio::spawn(async move {
            if let Err(e) = handle_chat_session(session, room).await {
                eprintln!("Error handling chat session: {:?}", e);
            }
        });
    }

    Ok(())
}

async fn handle_chat_session(session: server::Session, room: SharedChatRoom) -> Result<()> {
    let (mut send, mut recv) = session.accept_bi().await.context("Client failed to open chat stream")?;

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
        r.clients.insert(client_id, ChatClient {
            sender: tx,
        });
        r.broadcast(Bytes::from(format!("[System]: Client {} joined the chat\n", client_id)));
    }

    println!("Client {} joined the chat room.", client_id);

    // Writer task: forward messages from other clients to this client's stream
    let writer_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if let Err(e) = send.write_all(&msg).await {
                eprintln!("Failed to send chat message to client {}: {:?}", client_id, e);
                break;
            }
        }
        let _ = send.finish();
        println!("Chat writer task for Client {} finished.", client_id);
    });

    // Reader loop: read from client stream and broadcast to everyone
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

    // Unregister client
    {
        let mut r = room.lock().await;
        r.clients.remove(&client_id);
        r.broadcast(Bytes::from(format!("[System]: Client {} left the chat\n", client_id)));
    }

    println!("Client {} disconnected.", client_id);
    let _ = writer_task.await;
    Ok(())
}
