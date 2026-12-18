//! The network transport between devices: TCP over the tailnet, with TLS in both
//! directions. Each device has a key of its own, in a self-signed certificate, and pairing
//! is how devices learn each other's: a client pins the key of the daemon it dials, and a
//! daemon learns the key of whoever connects, then decides what that key may do. No
//! certificate authority is involved, so a device someone shares into your tailnet, or
//! anything else that reaches the port, still has to pair.
//!
//! Addresses take the form `KEY@HOST:PORT`, where KEY is the daemon's [`fingerprint`].
use crate::transport::{Listener, Peer, Stream, Transport};
use async_trait::async_trait;
use sha2::{Digest, Sha256};
use std::{io, path::Path, sync::Arc, time::Duration};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::mpsc,
};
use tokio_rustls::{
    rustls::{
        self,
        client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        crypto::{verify_tls12_signature, verify_tls13_signature, CryptoProvider},
        pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer, ServerName, UnixTime},
        server::danger::{ClientCertVerified, ClientCertVerifier},
        DigitallySignedStruct, DistinguishedName, SignatureScheme,
    },
    TlsAcceptor, TlsConnector,
};

/// The port daemons listen on, on their tailnet address.
pub const PORT: u16 = 47820;
/// How long a connection has to finish its TLS handshake.
const HANDSHAKE: Duration = Duration::from_secs(10);

/// A device's key: the SHA-256 of its certificate, in hex. Pairing exchanges these.
pub fn fingerprint(certificate: &[u8]) -> String {
    Sha256::digest(certificate)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// This device's certificate and private key.
pub struct Identity {
    certificate: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
    pub fingerprint: String,
}

impl Identity {
    /// The identity kept in `dir`, made on first use. Its private key is readable only by
    /// this user, like the rest of the data folder.
    pub fn load_or_create(dir: &Path) -> io::Result<Self> {
        let (certificate_path, key_path) =
            (dir.join("device-cert.pem"), dir.join("device-key.pem"));
        if !certificate_path.exists() || !key_path.exists() {
            let made =
                rcgen::generate_simple_self_signed(vec!["ht2".into()]).map_err(io::Error::other)?;
            std::fs::create_dir_all(dir)?;
            write_private(&key_path, made.key_pair.serialize_pem().as_bytes())?;
            std::fs::write(&certificate_path, made.cert.pem())?;
        }
        let invalid = |what: &str| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{what} in {} is not valid", dir.display()),
            )
        };
        let certificate = CertificateDer::from_pem_file(&certificate_path)
            .map_err(|_| invalid("The device certificate"))?;
        let key = PrivateKeyDer::from_pem_file(&key_path).map_err(|_| invalid("The device key"))?;
        Ok(Self {
            fingerprint: fingerprint(&certificate),
            certificate,
            key,
        })
    }

    fn chain(&self) -> (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>) {
        (vec![self.certificate.clone()], self.key.clone_key())
    }
}

fn write_private(path: &Path, body: &[u8]) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::{io::Write, os::unix::fs::OpenOptionsExt};
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(body)
    }
    #[cfg(not(unix))]
    std::fs::write(path, body)
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Splits `KEY@HOST:PORT`.
pub fn parse_address(address: &str) -> io::Result<(&str, &str)> {
    address
        .split_once('@')
        .filter(|(key, host)| key.len() == 64 && !host.is_empty())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{address} is not a device address (KEY@HOST:PORT)."),
            )
        })
}

/// Dials daemons over the tailnet as this device.
pub struct Tailnet {
    identity: Arc<Identity>,
}

impl Tailnet {
    pub fn new(identity: Arc<Identity>) -> Self {
        Self { identity }
    }
}

#[async_trait]
impl Transport for Tailnet {
    async fn connect(&self, address: &str) -> io::Result<Box<dyn Stream>> {
        let (key, host) = parse_address(address)?;
        let provider = provider();
        let (chain, private) = self.identity.chain();
        let config = rustls::ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Pinned {
                key: key.to_string(),
                provider,
            }))
            .with_client_auth_cert(chain, private)
            .map_err(io::Error::other)?;
        let tcp = tokio::time::timeout(HANDSHAKE, TcpStream::connect(host))
            .await
            .map_err(|_| {
                io::Error::new(io::ErrorKind::TimedOut, format!("{host} did not answer."))
            })??;
        let name = ServerName::try_from("ht2").map_err(io::Error::other)?;
        let stream = tokio::time::timeout(
            HANDSHAKE,
            TlsConnector::from(Arc::new(config)).connect(name, tcp),
        )
        .await
        .map_err(|_| {
            io::Error::new(
                io::ErrorKind::TimedOut,
                format!("{host} did not finish connecting."),
            )
        })??;
        Ok(Box::new(stream))
    }
}

/// Accepts devices on a tailnet address. Handshakes run on their own, so a peer that
/// stalls never holds up the next.
pub struct TailnetListener {
    accepted: mpsc::Receiver<(Box<dyn Stream>, Peer)>,
    pub address: std::net::SocketAddr,
}

impl TailnetListener {
    /// Listens on `address`, such as this device's tailnet IP and [`PORT`].
    pub async fn bind(address: &str, identity: &Identity) -> io::Result<Self> {
        let provider = provider();
        let (chain, private) = identity.chain();
        let config = rustls::ServerConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .with_client_cert_verifier(Arc::new(AnyKey { provider }))
            .with_single_cert(chain, private)
            .map_err(io::Error::other)?;
        let acceptor = TlsAcceptor::from(Arc::new(config));
        let tcp = TcpListener::bind(address).await?;
        let local = tcp.local_addr()?;
        let (send, accepted) = mpsc::channel(16);
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = tcp.accept().await else {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                if send.is_closed() {
                    return;
                }
                let (acceptor, send) = (acceptor.clone(), send.clone());
                tokio::spawn(async move {
                    let Ok(Ok(tls)) =
                        tokio::time::timeout(HANDSHAKE, acceptor.accept(stream)).await
                    else {
                        return;
                    };
                    let Some(key) = tls
                        .get_ref()
                        .1
                        .peer_certificates()
                        .and_then(|chain| chain.first())
                        .map(|certificate| fingerprint(certificate))
                    else {
                        return;
                    };
                    let _ = send
                        .send((Box::new(tls) as Box<dyn Stream>, Peer::Key(key)))
                        .await;
                });
            }
        });
        Ok(Self {
            accepted,
            address: local,
        })
    }
}

#[async_trait]
impl Listener for TailnetListener {
    async fn accept(&mut self) -> io::Result<(Box<dyn Stream>, Peer)> {
        self.accepted
            .recv()
            .await
            .ok_or_else(|| io::Error::other("The tailnet listener stopped."))
    }
}

/// Accepts only the daemon whose key the address names.
#[derive(Debug)]
struct Pinned {
    key: String,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if fingerprint(certificate) == self.key {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General(
                "That device's key changed since it was paired. Pair it again.".into(),
            ))
        }
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            certificate,
            signature,
            &self.provider.signature_verification_algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            certificate,
            signature,
            &self.provider.signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Takes any key that proves it holds its private half; the daemon then decides what that
/// key may do, which for a key it has not paired with is only to pair.
#[derive(Debug)]
struct AnyKey {
    provider: Arc<CryptoProvider>,
}

impl ClientCertVerifier for AnyKey {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn verify_client_cert(
        &self,
        _certificate: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        Ok(ClientCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            certificate,
            signature,
            &self.provider.signature_verification_algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            certificate,
            signature,
            &self.provider.signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}
