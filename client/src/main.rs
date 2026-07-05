use anyhow::{Context, Result};
use rustls::client::danger::{ServerCertVerifier, ServerCertVerified};
use rustls::{Error, SignatureScheme};
use std::net::ToSocketAddrs;
use std::sync::Arc;
use tokio::io::{stdin, AsyncBufReadExt, AsyncWriteExt, BufReader};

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

#[tokio::main]
async fn main() -> Result<()> {
    rustls::crypto::ring::default_provider()
        .install_default()
        .ok();

    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        anyhow::bail!("Usage: client <url> (e.g., https://127.0.0.1:4433/echo or https://127.0.0.1:4433/chat)");
    }

    let url_str = &args[1];
    let url = url::Url::parse(url_str).context("Failed to parse URL")?;

    let host = url.host_str().context("URL must have a host")?;
    let port = url.port().unwrap_or(4433);
    let server_addr = format!("{}:{}", host, port)
        .to_socket_addrs()
        .context("Failed to resolve host")?
        .next()
        .context("No address found for host")?;

    // Create the custom dangerous TLS client configuration to skip verification
    let mut tls_config = rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(NoCertificateVerification))
        .with_no_client_auth();

    tls_config.alpn_protocols = vec![web_transport_quinn::ALPN.as_bytes().to_vec()];

    let quinn_tls_config = quinn::crypto::rustls::QuicClientConfig::try_from(tls_config)
        .context("Failed to create quinn TLS client config")?;
    let client_config = quinn::ClientConfig::new(Arc::new(quinn_tls_config));

    // Setup Quinn client endpoint
    let mut endpoint = quinn::Endpoint::client("[::]:0".parse().unwrap())
        .context("Failed to create client endpoint")?;
    endpoint.set_default_client_config(client_config);

    println!("Connecting to {} (address: {})...", host, server_addr);
    let connection = endpoint
        .connect(server_addr, host)
        .context("Failed to initiate connection")?
        .await
        .context("Failed to establish QUIC connection")?;

    println!("Connection established. Upgrading to WebTransport session...");
    let quinn_session = web_transport_quinn::Session::connect(connection, url.clone())
        .await
        .context("WebTransport handshake failed")?;

    println!("WebTransport session established! Mode: {}", url.path());

    let session = web_transport::Session::from(quinn_session);

    // Open a bidirectional stream for sending and receiving messages
    println!("Opening bidirectional stream...");
    let (mut send, mut recv) = session
        .open_bi()
        .await
        .context("Failed to open bidirectional stream")?;

    println!("Stream opened. You can now type messages and press Enter to send.");

    // Spawn a task to read from stream and print to stdout
    let stdout_handle = tokio::spawn(async move {
        loop {
            match recv.read(4096).await {
                Ok(Some(bytes)) => {
                    if let Ok(text) = std::str::from_utf8(&bytes) {
                        print!("{}", text);
                    } else {
                        // Print binary as is or ignore
                        let _ = tokio::io::stdout().write_all(&bytes).await;
                    }
                    let _ = tokio::io::stdout().flush().await;
                }
                Ok(None) => {
                    println!("\nServer closed the stream.");
                    break;
                }
                Err(e) => {
                    eprintln!("\nError reading from stream: {:?}", e);
                    break;
                }
            }
        }
    });

    // Read lines from stdin and write to stream
    let stdin = stdin();
    let mut reader = BufReader::new(stdin).lines();

    while let Some(line) = reader.next_line().await? {
        let msg = format!("{}\n", line);
        let mut data = msg.as_bytes();
        while !data.is_empty() {
            match send.write(data).await {
                Ok(0) => {
                    anyhow::bail!("Send stream closed by peer");
                }
                Ok(n) => {
                    data = &data[n..];
                }
                Err(e) => {
                    anyhow::bail!("Error writing to stream: {:?}", e);
                }
            }
        }
    }

    // Finished writing
    let _ = send.finish();
    let _ = stdout_handle.await;

    println!("Client finished.");
    Ok(())
}
