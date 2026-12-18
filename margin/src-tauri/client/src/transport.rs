//! How bytes reach a daemon. Everything above this module, the protocol, pairing and
//! portals, sees only a [`Stream`], so a new transport (Tailscale, later iroh) is one more
//! implementation of [`Transport`] and [`Listener`].
//!
//! [`LocalSocket`] connects a client to the daemon on the same computer: a Unix socket in
//! the daemon's data folder, or a named pipe on Windows. Only the user who owns the data
//! folder can open it, so a local connection needs no further proof of who is asking.
use async_trait::async_trait;
use std::{io, path::Path};
use tokio::io::{AsyncRead, AsyncWrite};

/// A two-way byte stream to or from a peer.
pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

/// Opens streams to daemons, given addresses in this transport's own form.
#[async_trait]
pub trait Transport: Send + Sync {
    async fn connect(&self, address: &str) -> io::Result<Box<dyn Stream>>;
}

/// Who is on the other end of an accepted stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Peer {
    /// A client on this computer, as this user: trusted as the user is.
    Local,
    /// A device that proved it holds this key, which pairing may or may not have trusted.
    Key(String),
}

/// Accepts streams from peers.
#[async_trait]
pub trait Listener: Send {
    async fn accept(&mut self) -> io::Result<(Box<dyn Stream>, Peer)>;
}

/// The daemon on this computer.
pub struct LocalSocket;

impl LocalSocket {
    /// The address of the daemon whose data folder is `data_dir`. Each data folder, such as
    /// a development build's, has its own daemon.
    pub fn address(data_dir: &Path) -> String {
        #[cfg(unix)]
        return data_dir.join("daemon.sock").to_string_lossy().into_owned();
        #[cfg(windows)]
        return format!(
            r"\\.\pipe\heffatron2000-{:016x}",
            fnv1a(data_dir.to_string_lossy().as_bytes())
        );
    }

    /// Starts accepting local clients at `address`. Fails when another daemon already
    /// listens there.
    pub async fn listen(address: &str) -> io::Result<Box<dyn Listener>> {
        imp::listen(address).await
    }
}

#[async_trait]
impl Transport for LocalSocket {
    async fn connect(&self, address: &str) -> io::Result<Box<dyn Stream>> {
        imp::connect(address).await
    }
}

/// A hash that stays the same across Rust releases, unlike `DefaultHasher`, so every build
/// names the same pipe for a data folder.
#[cfg(windows)]
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
    })
}

#[cfg(unix)]
mod imp {
    use super::{Listener, Peer, Stream};
    use async_trait::async_trait;
    use std::{io, os::unix::fs::PermissionsExt};
    use tokio::net::{UnixListener, UnixStream};

    pub async fn connect(address: &str) -> io::Result<Box<dyn Stream>> {
        Ok(Box::new(UnixStream::connect(address).await?))
    }

    pub async fn listen(address: &str) -> io::Result<Box<dyn Listener>> {
        // A socket file outlives a daemon that crashed; replace it only when nothing answers.
        if std::fs::symlink_metadata(address).is_ok() {
            if UnixStream::connect(address).await.is_ok() {
                return Err(io::Error::new(
                    io::ErrorKind::AddrInUse,
                    "Another heffatron2000 daemon is already running for this data folder.",
                ));
            }
            std::fs::remove_file(address)?;
        }
        let listener = UnixListener::bind(address)?;
        std::fs::set_permissions(address, std::fs::Permissions::from_mode(0o600))?;
        Ok(Box::new(Local(listener)))
    }

    struct Local(UnixListener);

    #[async_trait]
    impl Listener for Local {
        async fn accept(&mut self) -> io::Result<(Box<dyn Stream>, Peer)> {
            Ok((Box::new(self.0.accept().await?.0), Peer::Local))
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::{Listener, Peer, Stream};
    use async_trait::async_trait;
    use std::{io, time::Duration};
    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};

    /// ERROR_PIPE_BUSY: every instance is taken until the daemon creates the next one.
    const PIPE_BUSY: i32 = 231;

    pub async fn connect(address: &str) -> io::Result<Box<dyn Stream>> {
        for _ in 0..50 {
            match ClientOptions::new().open(address) {
                Ok(client) => return Ok(Box::new(client)),
                Err(error) if error.raw_os_error() == Some(PIPE_BUSY) => {
                    tokio::time::sleep(Duration::from_millis(20)).await
                }
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "The heffatron2000 daemon is busy.",
        ))
    }

    pub async fn listen(address: &str) -> io::Result<Box<dyn Listener>> {
        // The first instance fails if another daemon owns the name. Named pipes refuse
        // clients from other computers by default.
        let next = ServerOptions::new()
            .first_pipe_instance(true)
            .create(address)
            .map_err(|error| match error.kind() {
                io::ErrorKind::PermissionDenied => io::Error::new(
                    io::ErrorKind::AddrInUse,
                    "Another heffatron2000 daemon is already running for this data folder.",
                ),
                _ => error,
            })?;
        Ok(Box::new(Pipe {
            address: address.into(),
            next,
        }))
    }

    struct Pipe {
        address: String,
        /// The instance waiting for the next client.
        next: NamedPipeServer,
    }

    #[async_trait]
    impl Listener for Pipe {
        async fn accept(&mut self) -> io::Result<(Box<dyn Stream>, Peer)> {
            self.next.connect().await?;
            let waiting = ServerOptions::new().create(&self.address)?;
            Ok((
                Box::new(std::mem::replace(&mut self.next, waiting)),
                Peer::Local,
            ))
        }
    }
}
