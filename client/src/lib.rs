use anyhow::{Context, Result};
use bytes::Bytes;
use rustls::client::danger::{ServerCertVerifier, ServerCertVerified};
use rustls::{Error, SignatureScheme};
use std::net::ToSocketAddrs;
use std::sync::Arc;

// Custom TLS verifier that allows cert verification bypass or verification based on fingerprinted SHA-256 cert hashes
#[derive(Debug)]
pub struct CustomCertVerifier {
    pub bypass: bool,
    pub allowed_fingerprints: Vec<Vec<u8>>,
}

impl ServerCertVerifier for CustomCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if self.bypass {
            return Ok(ServerCertVerified::assertion());
        }
        let fingerprint = ring::digest::digest(&ring::digest::SHA256, end_entity.as_ref());
        if self.allowed_fingerprints.iter().any(|f| f == fingerprint.as_ref()) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer))
        }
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

pub struct WebTransportClient {
    endpoint: quinn::Endpoint,
}

impl WebTransportClient {
    /// Create a new WebTransport client
    pub fn new(bypass_cert_validation: bool, allowed_fingerprints: Vec<Vec<u8>>) -> Result<Self> {
        let mut tls_config = rustls::ClientConfig::builder()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(CustomCertVerifier {
                bypass: bypass_cert_validation,
                allowed_fingerprints,
            }))
            .with_no_client_auth();

        tls_config.alpn_protocols = vec![web_transport_quinn::ALPN.as_bytes().to_vec()];

        let quinn_tls_config = quinn::crypto::rustls::QuicClientConfig::try_from(tls_config)
            .context("Failed to create quinn TLS client config")?;
        let mut client_config = quinn::ClientConfig::new(Arc::new(quinn_tls_config));

        // Configure transport settings with idle timeouts for robustness and quick failure detection
        let mut transport_config = quinn::TransportConfig::default();
        transport_config.max_idle_timeout(Some(std::time::Duration::from_secs(2).try_into().unwrap()));
        client_config.transport_config(Arc::new(transport_config));

        let mut endpoint = quinn::Endpoint::client("[::]:0".parse().unwrap())
            .context("Failed to create client endpoint")?;
        endpoint.set_default_client_config(client_config);

        Ok(Self { endpoint })
    }

    /// Establish a connection to a WebTransport server
    pub async fn connect(&self, url: &url::Url) -> Result<Session> {
        let host = url.host_str().context("URL must have a host")?;
        let port = url.port().unwrap_or(4433);
        let server_addr = format!("{}:{}", host, port)
            .to_socket_addrs()
            .context("Failed to resolve host")?
            .next()
            .context("No address found for host")?;

        let connection = self.endpoint
            .connect(server_addr, host)
            .context("Failed to initiate connection")?
            .await
            .context("Failed to establish QUIC connection")?;

        let quinn_session = web_transport_quinn::Session::connect(connection, url.clone())
            .await
            .context("WebTransport handshake failed")?;

        let session = web_transport::Session::from(quinn_session);
        Ok(Session { inner: session })
    }
}

pub struct Session {
    inner: web_transport::Session,
}

impl Session {
    /// Open a new bidirectional stream
    pub async fn open_bi(&self) -> Result<(SendStream, RecvStream)> {
        let (send, recv) = self.inner.open_bi().await.context("Failed to open bi-stream")?;
        Ok((SendStream { inner: send }, RecvStream { inner: recv }))
    }

    /// Open a new unidirectional send stream
    pub async fn open_uni(&self) -> Result<SendStream> {
        let send = self.inner.open_uni().await.context("Failed to open uni-stream")?;
        Ok(SendStream { inner: send })
    }

    /// Accept an incoming bidirectional stream
    pub async fn accept_bi(&self) -> Result<(SendStream, RecvStream)> {
        let (send, recv) = self.inner.accept_bi().await.context("Failed to accept bi-stream")?;
        Ok((SendStream { inner: send }, RecvStream { inner: recv }))
    }

    /// Accept an incoming unidirectional receive stream
    pub async fn accept_uni(&self) -> Result<RecvStream> {
        let recv = self.inner.accept_uni().await.context("Failed to accept uni-stream")?;
        Ok(RecvStream { inner: recv })
    }

    /// Send a datagram unreliably
    pub async fn send_datagram(&self, data: Bytes) -> Result<()> {
        self.inner.send_datagram(data).await.context("Failed to send datagram")
    }

    /// Receive a datagram
    pub async fn recv_datagram(&self) -> Result<Bytes> {
        self.inner.recv_datagram().await.context("Failed to receive datagram")
    }

    /// Close the session with a status code and reason
    pub fn close(&self, code: u32, reason: &str) {
        self.inner.close(code, reason);
    }
}

pub struct SendStream {
    inner: web_transport::SendStream,
}

impl SendStream {
    /// Write data to the stream, returning number of bytes written
    pub async fn write(&mut self, data: &[u8]) -> Result<usize> {
        self.inner.write(data).await.context("Failed to write to stream")
    }

    /// Write all data to the stream
    pub async fn write_all(&mut self, mut data: &[u8]) -> Result<()> {
        while !data.is_empty() {
            let n = self.write(data).await?;
            if n == 0 {
                anyhow::bail!("Stream closed by peer");
            }
            data = &data[n..];
        }
        Ok(())
    }

    /// Signal that writing has finished (sends FIN)
    pub fn finish(&mut self) -> Result<()> {
        self.inner.finish().context("Failed to finish stream")
    }

    /// Reset/abort the send stream with an error code
    pub fn reset(&mut self, code: u32) {
        self.inner.reset(code);
    }
}

pub struct RecvStream {
    inner: web_transport::RecvStream,
}

impl RecvStream {
    /// Read data from the stream up to `limit` bytes
    pub async fn read(&mut self, limit: usize) -> Result<Option<Bytes>> {
        self.inner.read(limit).await.context("Failed to read from stream")
    }
}

