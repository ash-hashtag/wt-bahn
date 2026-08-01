use anyhow::{Context, Result};
use bytes::Bytes;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use std::net::SocketAddr;

pub struct WebTransportServer {
    inner: web_transport_quinn::Server,
    cert_hash: Option<String>,
}

impl WebTransportServer {
    pub fn new(addr: SocketAddr, certs: Vec<CertificateDer<'static>>, key: PrivateKeyDer<'static>) -> Result<Self> {
        let cert_hash = if !certs.is_empty() {
            let fingerprint = ring::digest::digest(&ring::digest::SHA256, certs[0].as_ref());
            let fingerprint_hex: String = fingerprint
                .as_ref()
                .iter()
                .map(|b| format!("{:02x}", b))
                .collect::<Vec<_>>()
                .join(":");
            Some(fingerprint_hex)
        } else {
            None
        };

        let builder = web_transport_quinn::ServerBuilder::new().with_addr(addr);
        let inner = builder
            .with_certificate(certs, key)
            .context("Failed to build server configuration")?;

        Ok(Self { inner, cert_hash })
    }

    /// Automatically generate self-signed certificates and bind to `addr`
    pub fn with_auto_cert(addr: SocketAddr) -> Result<Self> {
        let subject_alt_names = vec!["localhost".to_string(), "127.0.0.1".to_string()];
        let certified_key = rcgen::generate_simple_self_signed(subject_alt_names)
            .context("Failed to generate self-signed cert")?;

        let cert_der = CertificateDer::from(certified_key.cert.der().to_vec());
        let key_der = PrivateKeyDer::Pkcs8(certified_key.key_pair.serialize_der().into());

        Self::new(addr, vec![cert_der], key_der)
    }

    /// Accept the next incoming connection request
    pub async fn accept(&mut self) -> Option<IncomingSession> {
        let req = self.inner.accept().await?;
        Some(IncomingSession { inner: req })
    }

    /// Retrieve the SHA-256 fingerprint hex string of the server's certificate
    pub fn cert_hash_sha256(&self) -> Option<&str> {
        self.cert_hash.as_deref()
    }

    /// Retrieve the local socket address the server is bound to
    pub fn local_addr(&self) -> Result<SocketAddr> {
        self.inner.local_addr().context("Failed to get local address")
    }
}

pub struct IncomingSession {
    inner: web_transport_quinn::Request,
}

impl IncomingSession {
    /// Retrieve the URL requested by the client
    pub fn url(&self) -> &url::Url {
        &self.inner.url
    }

    /// Retrieve the URL path requested by the client
    pub fn path(&self) -> &str {
        self.inner.url.path()
    }

    /// Retrieve the remote address of the client
    pub fn remote_addr(&self) -> SocketAddr {
        self.inner.conn().remote_address()
    }

    /// Accept the session request, performing the WebTransport handshake
    pub async fn accept(self) -> Result<Session> {
        let quinn_session = self.inner.ok().await.context("WebTransport handshake failed")?;
        Ok(Session { inner: web_transport::Session::from(quinn_session) })
    }

    /// Reject the session request with an HTTP status code
    pub async fn reject(self, status: u16) -> Result<()> {
        let status_code = web_transport_quinn::http::StatusCode::from_u16(status)
            .unwrap_or(web_transport_quinn::http::StatusCode::NOT_FOUND);
        self.inner.reject(status_code).await.context("Failed to reject session request")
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
