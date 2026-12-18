//! A client's connection to one daemon: the handshake, calls matched to their replies,
//! and the daemon's events.
use crate::{
    protocol::{
        Call, Capability, ClientFrame, ClientRequest, DaemonFrame, Device, Event, Hello, Refusal,
        Welcome, OLDEST_SUPPORTED, PROTOCOL_VERSION,
    },
    transport::{Stream, Transport},
};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader, ReadHalf, WriteHalf},
    sync::{broadcast, oneshot, watch},
};

/// Answers what the daemon asks of this client, such as an `ht2 browser` request.
pub type RequestHandler = Arc<
    dyn Fn(ClientRequest) -> Pin<Box<dyn Future<Output = Result<Value, String>> + Send>>
        + Send
        + Sync,
>;
type Writer = Arc<tokio::sync::Mutex<WriteHalf<Box<dyn Stream>>>>;
type Waiting = Arc<Mutex<Option<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>>;

/// How many events a slow subscriber may fall behind before it misses some.
const EVENT_BACKLOG: usize = 4096;

pub struct Client {
    /// What the daemon said about itself when it accepted this client.
    pub welcome: Welcome,
    writer: Writer,
    /// Calls waiting for their reply; None once the connection closed.
    waiting: Waiting,
    next_id: AtomicU64,
    events: broadcast::Sender<Event>,
    /// Becomes true once the daemon closed the connection.
    closed: watch::Receiver<bool>,
}

impl Client {
    /// Connects to the daemon at `address` as `device`. `capabilities` say what this
    /// client can do for the daemon, and `handler` does it.
    pub async fn connect(
        transport: &dyn Transport,
        address: &str,
        device: Device,
        capabilities: Vec<Capability>,
        handler: Option<RequestHandler>,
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
                capabilities,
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
        let (waiting_for_reader, events_for_reader) = (waiting.clone(), events.clone());
        let writer: Writer = Arc::new(tokio::sync::Mutex::new(write));
        let reader_writer = writer.clone();
        let (close, closed) = watch::channel(false);
        tokio::spawn(async move {
            read_frames(
                lines,
                waiting_for_reader,
                events_for_reader,
                reader_writer,
                handler,
            )
            .await;
            let _ = close.send(true);
        });
        Ok(Self {
            welcome,
            writer,
            waiting,
            next_id: AtomicU64::new(1),
            events,
            closed,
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

    /// Waits until the daemon closes the connection.
    pub async fn closed(&self) {
        let mut closed = self.closed.clone();
        let _ = closed.wait_for(|closed| *closed).await;
    }

    /// Hangs up; the daemon then closes its side, and [`Client::closed`] returns.
    pub async fn close(&self) {
        let _ = self.writer.lock().await.shutdown().await;
    }

    /// False once the daemon closed the connection.
    pub fn is_open(&self) -> bool {
        self.waiting.lock().unwrap().is_some()
    }
}

impl Drop for Client {
    /// Closes this side of the connection, so the daemon forgets the client. The reader
    /// task keeps the write half for answering requests, so dropping it is not enough.
    fn drop(&mut self) {
        let writer = self.writer.clone();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                let _ = writer.lock().await.shutdown().await;
            });
        }
    }
}

const CLOSED: &str = "The connection to the heffatron2000 daemon closed.";

async fn read_frames(
    mut lines: tokio::io::Lines<BufReader<ReadHalf<Box<dyn Stream>>>>,
    waiting: Waiting,
    events: broadcast::Sender<Event>,
    writer: Writer,
    handler: Option<RequestHandler>,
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
            DaemonFrame::Request { id, request } => {
                let (writer, handler) = (writer.clone(), handler.clone());
                tokio::spawn(async move {
                    let result = match handler {
                        Some(handler) => handler(request).await,
                        None => Err("This client cannot do that.".into()),
                    };
                    let (value, error) = match result {
                        Ok(value) => (Some(value), None),
                        Err(error) => (None, Some(error)),
                    };
                    let reply = ClientFrame::Reply { id, value, error };
                    let _ = write_line(&mut *writer.lock().await, &reply).await;
                });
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
