//! Portals: a port on this device that reaches a loopback port on a daemon's computer,
//! such as a dev server on a Pi that listens only on its own `localhost`.
//!
//! Each connection to the local port opens its own stream to the daemon. Its first line
//! asks for a port, [`PortalRequest`]; the daemon answers with one line, then both sides
//! copy bytes until either closes. Raw TCP, so WebSockets and hot reload work.
use crate::{
    connection::write_line,
    protocol::Refusal,
    transport::{Stream, Transport},
};
use serde::{Deserialize, Serialize};
use std::{net::TcpListener as StdListener, sync::Arc};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    net::TcpListener,
};

/// The first line of a portal stream, instead of a greeting.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PortalRequest {
    /// The loopback port on the daemon's computer.
    pub portal: u16,
}

/// The daemon's answer when it connected to the port.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PortalOpen {
    pub portal: String,
}

/// The longest answer line read before giving up on a daemon.
const MAX_ANSWER: usize = 4096;

/// Opens a stream to `port` on the computer of the daemon at `address`.
pub async fn open(
    transport: &dyn Transport,
    address: &str,
    port: u16,
) -> Result<Box<dyn Stream>, String> {
    let mut stream = transport
        .connect(address)
        .await
        .map_err(|error| format!("Could not reach the daemon: {error}"))?;
    write_line(&mut stream, &PortalRequest { portal: port }).await?;
    let line = first_line(&mut stream, MAX_ANSWER)
        .await
        .ok_or("The daemon closed the portal.")?;
    if let Ok(refusal) = serde_json::from_slice::<Refusal>(&line) {
        return Err(refusal.refused);
    }
    serde_json::from_slice::<PortalOpen>(&line)
        .map_err(|_| "The daemon does not know portals. Update it.".to_string())?;
    Ok(stream)
}

/// Reads one line of at most `max` bytes, byte by byte, so nothing after it is read into
/// a buffer: a portal's bytes follow its first line on the same stream. None when the
/// stream closes or the line is too long.
pub async fn first_line(stream: &mut (impl AsyncRead + Unpin), max: usize) -> Option<Vec<u8>> {
    let mut line = Vec::new();
    loop {
        let byte = stream.read_u8().await.ok()?;
        if byte == b'\n' {
            return Some(line);
        }
        if line.len() >= max {
            return None;
        }
        line.push(byte);
    }
}

/// Listens on this device's loopback for a portal to `port`: on `port` itself when it is
/// free, so pages that name it keep working, else on any free port. Answers the listener
/// and the port it took.
pub fn bind(port: u16) -> std::io::Result<(StdListener, u16)> {
    let listener =
        StdListener::bind(("127.0.0.1", port)).or_else(|_| StdListener::bind(("127.0.0.1", 0)))?;
    listener.set_nonblocking(true)?;
    let local = listener.local_addr()?.port();
    Ok((listener, local))
}

/// Forwards every connection to `listener` to `port` on the daemon at `address`, until
/// the task is dropped or aborted.
pub async fn serve(
    listener: StdListener,
    transport: Arc<dyn Transport>,
    address: String,
    port: u16,
) -> std::io::Result<()> {
    let listener = TcpListener::from_std(listener)?;
    loop {
        let (mut local, _) = listener.accept().await?;
        let (transport, address) = (transport.clone(), address.clone());
        tokio::spawn(async move {
            match open(&*transport, &address, port).await {
                Ok(mut remote) => {
                    let _ = tokio::io::copy_bidirectional(&mut local, &mut remote).await;
                }
                // Closing the connection is all a browser can be told.
                Err(error) => eprintln!("ht2 portal to port {port}: {error}"),
            }
        });
    }
}
