//! A client's connection to one daemon: the handshake, calls matched to their replies,
//! and the daemon's events.
use crate::{
    protocol::{
        Call, ClientFrame, DaemonFrame, Device, Event, Hello, Refusal, Welcome, OLDEST_SUPPORTED,
        PROTOCOL_VERSION,
    },
    transport::{Stream, Transport},
};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader, ReadHalf, WriteHalf},
    sync::{broadcast, oneshot},
};

type Waiting = Arc<Mutex<Option<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>>;

/// How many events a slow subscriber may fall behind before it misses some.
const EVENT_BACKLOG: usize = 4096;

pub struct Client {
    /// What the daemon said about itself when it accepted this client.
    pub welcome: Welcome,
    writer: tokio::sync::Mutex<WriteHalf<Box<dyn Stream>>>,
    /// Calls waiting for their reply; None once the connection closed.
    waiting: Waiting,
    next_id: AtomicU64,
    events: broadcast::Sender<Event>,
}

impl Client {
    /// Connects to the daemon at `address` as `device`.
    pub async fn connect(
        transport: &dyn Transport,
        address: &str,
        device: Device,
    ) -> Result<Self, String> {
        let stream = transport
            .connect(address)
            .await
            .map_err(|error| format!("Could not reach the heffatron2000 daemon: {error}"))?;
        let (read, mut write) = tokio::io::split(stream);
        let mut lines = BufReader::new(read).lines();
        write_line(
            &mut write,
            &Hello {
                protocol: PROTOCOL_VERSION,
                device,
            },
        )
        .await?;
        let line = lines
            .next_line()
            .await
            .map_err(|e| e.to_string())?
            .ok_or("The daemon closed the connection before answering.")?;
        if let Ok(refusal) = serde_json::from_str::<Refusal>(&line) {
            return Err(refusal.refused);
        }
        let welcome: Welcome = serde_json::from_str(&line)
            .map_err(|error| format!("The daemon's answer was unreadable: {error}"))?;
        if welcome.protocol < OLDEST_SUPPORTED {
            return Err(format!(
                "The heffatron2000 daemon speaks protocol {}, older than this app supports ({OLDEST_SUPPORTED}). Update it.",
                welcome.protocol
            ));
        }
        let waiting: Waiting = Arc::new(Mutex::new(Some(HashMap::new())));
        let (events, _) = broadcast::channel(EVENT_BACKLOG);
        tokio::spawn(read_frames(lines, waiting.clone(), events.clone()));
        Ok(Self {
            welcome,
            writer: tokio::sync::Mutex::new(write),
            waiting,
            next_id: AtomicU64::new(1),
            events,
        })
    }

    /// Sends `call` and waits for its reply.
    pub async fn call(&self, call: Call) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (reply, answer) = oneshot::channel();
        self.waiting
            .lock()
            .unwrap()
            .as_mut()
            .ok_or(CLOSED)?
            .insert(id, reply);
        let sent = write_line(
            &mut *self.writer.lock().await,
            &ClientFrame::Call { id, call },
        )
        .await;
        if let Err(error) = sent {
            if let Some(waiting) = self.waiting.lock().unwrap().as_mut() {
                waiting.remove(&id);
            }
            return Err(error);
        }
        answer.await.map_err(|_| CLOSED.to_string())?
    }

    /// Sends `call` and reads its reply as `T`.
    pub async fn call_as<T: DeserializeOwned>(&self, call: Call) -> Result<T, String> {
        let value = self.call(call).await?;
        serde_json::from_value(value)
            .map_err(|error| format!("The daemon's reply was unreadable: {error}"))
    }

    /// The daemon's events from now on.
    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    /// False once the daemon closed the connection.
    pub fn is_open(&self) -> bool {
        self.waiting.lock().unwrap().is_some()
    }
}

const CLOSED: &str = "The connection to the heffatron2000 daemon closed.";

async fn read_frames(
    mut lines: tokio::io::Lines<BufReader<ReadHalf<Box<dyn Stream>>>>,
    waiting: Waiting,
    events: broadcast::Sender<Event>,
) {
    while let Ok(Some(line)) = lines.next_line().await {
        // A frame this build cannot read is from a newer daemon; skip it.
        let Ok(frame) = serde_json::from_str::<DaemonFrame>(&line) else {
            continue;
        };
        match frame {
            DaemonFrame::Reply { id, value, error } => {
                let reply = waiting.lock().unwrap().as_mut().and_then(|w| w.remove(&id));
                if let Some(reply) = reply {
                    let _ = reply.send(match error {
                        Some(error) => Err(error),
                        None => Ok(value.unwrap_or(Value::Null)),
                    });
                }
            }
            DaemonFrame::Event { event } => {
                let _ = events.send(event);
            }
            DaemonFrame::Unknown => {}
        }
    }
    // Dropping the senders fails every call still waiting.
    waiting.lock().unwrap().take();
}

/// Writes `value` as one JSON line.
pub async fn write_line(
    writer: &mut (impl AsyncWrite + Unpin),
    value: &impl Serialize,
) -> Result<(), String> {
    let mut line = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    line.push(b'\n');
    writer.write_all(&line).await.map_err(|e| e.to_string())?;
    writer.flush().await.map_err(|e| e.to_string())
}
