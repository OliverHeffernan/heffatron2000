//! What heffatron2000's clients share: the protocol a client and a daemon speak, the
//! transports that carry it, and a client connection. The desktop app and `ht2` link this
//! crate, and later the iOS app will through UniFFI, so its public types stay plain data:
//! no Tauri, no UI.
pub mod actions;
pub mod connection;
pub mod layout;
pub mod model;
pub mod portal;
pub mod protocol;
#[cfg(feature = "tls")]
pub mod tailnet;
pub mod transport;

pub use connection::Client;
