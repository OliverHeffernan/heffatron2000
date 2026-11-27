use serde_json::{json, Value};
use std::{
    collections::HashMap,
    ffi::OsString,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::{mpsc, oneshot, Mutex},
};

type Reply = oneshot::Sender<Result<Value, String>>;

/// GUI applications on macOS do not inherit a login shell's PATH.
fn search_path() -> Option<OsString> {
    let mut paths: Vec<PathBuf> =
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    paths.extend([
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ]);
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home = PathBuf::from(home);
        paths.extend([
            home.join(".local/bin"),
            home.join(".cargo/bin"),
            home.join(".npm-global/bin"),
            home.join("AppData/Roaming/npm"),
        ]);
    }
    std::env::join_paths(paths).ok()
}

pub fn executable(name: &str) -> Result<PathBuf, String> {
    which::which_in(
        name,
        search_path(),
        std::env::current_dir().map_err(|e| e.to_string())?,
    )
    .map_err(|_| {
        format!(
            "{name} was not found. Install it, or set the full Codex executable path in Settings."
        )
    })
}

pub fn command(path: &str) -> Result<Command, String> {
    let executable = executable(path)?;
    let mut command = if executable
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
    {
        // Official npm shim: invoke its JS entry with Node, never cmd /C plus user text.
        let script = executable
            .parent()
            .unwrap()
            .join("node_modules/@openai/codex/bin/codex.js");
        if !script.is_file() {
            return Err("Select codex.exe or the official npm Codex shim; arbitrary .cmd/.bat wrappers are not supported.".into());
        }
        let mut command = Command::new(crate::codex::executable("node")?);
        command.arg(script);
        command
    } else {
        Command::new(executable)
    };
    if let Some(path) = search_path() {
        command.env("PATH", path);
    }
    command.kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    Ok(command)
}

pub async fn version(path: &str) -> Result<String, String> {
    let output = tokio::time::timeout(
        Duration::from_secs(10),
        command(path)?.arg("--version").output(),
    )
    .await
    .map_err(|_| "Codex --version timed out".to_string())?
    .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("Codex --version failed. Check the executable path.".into());
    }
    let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !version.starts_with("codex-cli 0.172.") {
        return Err(format!("{version} is outside the tested protocol range. This build supports Codex CLI 0.172.x (developed against 0.172.0)."));
    }
    Ok(version)
}

pub struct Client {
    stdin: Mutex<ChildStdin>,
    child: Mutex<Child>,
    pending: Arc<Mutex<HashMap<u64, Reply>>>,
    sequence: AtomicU64,
    pub events: Mutex<mpsc::Receiver<Value>>,
    pid: u32,
}

impl Client {
    pub async fn start(path: &str, cwd: &Path) -> Result<Arc<Self>, String> {
        Self::start_with_mode(path, cwd, false).await
    }

    pub async fn start_with_mode(
        path: &str,
        cwd: &Path,
        read_only: bool,
    ) -> Result<Arc<Self>, String> {
        version(path).await?;
        let mut client = Self::initialize(path, cwd, read_only, &[]).await?;
        if read_only {
            let result = async {
                let config = client.request("config/read", json!({"includeLayers":false})).await?;
                let servers: Vec<String> = config["config"]["mcp_servers"].as_object().into_iter().flatten()
                    .map(|(name, _)| name.clone()).collect();
                if !servers.is_empty() {
                    client.close().await;
                    client = Self::initialize(path, cwd, true, &servers).await?;
                }
                let config = client.request("config/read", json!({"includeLayers":false})).await?;
                if config["config"]["mcp_servers"].as_object().into_iter().flatten().any(|(_, server)| server["enabled"] != false) {
                    return Err("Cannot disable inherited MCP servers for the explanation session. No review turn was started.".to_string());
                }
                for feature in ["apps", "plugins", "shell_tool", "unified_exec", "multi_agent", "multi_agent_v2", "browser_use", "computer_use", "remote_plugin", "remote_control"] {
                    if config["config"]["features"][feature] != false {
                        return Err(format!("Cannot disable {feature} for the explanation session. No review turn was started."));
                    }
                }
                if config["config"]["web_search"] != "disabled" { return Err("Cannot disable web search for explanations.".into()); }
                Ok(())
            }.await;
            if let Err(error) = result {
                client.close().await;
                return Err(error);
            }
        }
        Ok(client)
    }

    async fn initialize(
        path: &str,
        cwd: &Path,
        read_only: bool,
        disabled_servers: &[String],
    ) -> Result<Arc<Self>, String> {
        let mut process = command(path)?;
        if read_only {
            // A filesystem sandbox alone cannot constrain MCP, browser, or app tools.
            // Keep explanation turns tool-free rather than inheriting those integrations.
            for setting in [
                "features.apps=false",
                "features.plugins=false",
                "features.shell_tool=false",
                "features.unified_exec=false",
                "features.multi_agent=false",
                "features.multi_agent_v2=false",
                "features.browser_use=false",
                "features.computer_use=false",
                "features.remote_plugin=false",
                "features.remote_control=false",
                "web_search=\"disabled\"",
            ] {
                process.args(["-c", setting]);
            }
            // CLI config tables merge: `mcp_servers={}` does NOT clear existing servers.
            if !disabled_servers.is_empty() {
                let entries = disabled_servers
                    .iter()
                    .map(|name| {
                        format!("{}={{enabled=false}}", serde_json::to_string(name).unwrap())
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                process.args(["-c", &format!("mcp_servers={{{entries}}}")]);
            }
        }
        let mut child = process
            .arg("app-server")
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Cannot start codex app-server: {e}"))?;
        let pid = child.id().ok_or("Codex process has no ID")?;
        let stdin = child.stdin.take().ok_or("Codex stdin unavailable")?;
        let stdout = child.stdout.take().ok_or("Codex stdout unavailable")?;
        let stderr = child.stderr.take().ok_or("Codex stderr unavailable")?;
        let pending = Arc::new(Mutex::new(HashMap::<u64, Reply>::new()));
        let (tx, rx) = mpsc::channel(256);
        let replies = pending.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line).await {
                    Ok(0) => break,
                    Ok(_) => match serde_json::from_str::<Value>(&line) {
                        Ok(message) => {
                            if message.get("method").is_none() {
                                if let Some(id) = message["id"].as_u64() {
                                    if let Some(reply) = replies.lock().await.remove(&id) {
                                        let result = if message.get("error").is_some() {
                                            Err(format!(
                                                "Codex: {}",
                                                message["error"]["message"]
                                                    .as_str()
                                                    .unwrap_or("request failed")
                                            ))
                                        } else {
                                            Ok(message["result"].clone())
                                        };
                                        let _ = reply.send(result);
                                    }
                                }
                            } else if tx.send(message).await.is_err() {
                                break;
                            }
                        }
                        Err(_) => {
                            let _ = tx.send(json!({"method":"margin/protocolError","params":{"message":"Codex returned malformed JSON. The session was stopped; no request was replayed."}})).await;
                            break;
                        }
                    },
                    Err(_) => break,
                }
            }
            for (_, sender) in replies.lock().await.drain() {
                let _ = sender.send(Err("Codex disconnected. The request may have run; inspect the task before continuing.".into()));
            }
            let _ = tx.send(json!({"method":"margin/disconnected"})).await;
        });
        tokio::spawn(async move {
            // Drain stderr to avoid pipe deadlock; credentials/config output is not persisted.
            let mut reader = stderr;
            let mut bytes = [0; 4096];
            while matches!(reader.read(&mut bytes).await, Ok(n) if n > 0) {}
        });
        let client = Arc::new(Self {
            stdin: Mutex::new(stdin),
            child: Mutex::new(child),
            pending,
            sequence: AtomicU64::new(1),
            events: Mutex::new(rx),
            pid,
        });
        if let Err(error) = client
            .request(
                "initialize",
                json!({"clientInfo":{"name":"heffatron2000_local","title":"heffatron2000","version":"0.1.0"}}),
            )
            .await
        {
            client.close().await;
            return Err(error);
        }
        if let Err(error) = client
            .send(json!({"method":"initialized","params":{}}))
            .await
        {
            client.close().await;
            return Err(error);
        }
        Ok(client)
    }
    pub async fn send(&self, value: Value) -> Result<(), String> {
        let mut bytes = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        let mut stdin = self.stdin.lock().await;
        stdin.write_all(&bytes).await.map_err(|e| {
            format!("Codex connection failed: {e}. The request may have run; it was not replayed.")
        })?;
        stdin.flush().await.map_err(|e| e.to_string())
    }
    pub async fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.sequence.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        if let Err(error) = self
            .send(json!({"id":id,"method":method,"params":params}))
            .await
        {
            self.pending.lock().await.remove(&id);
            return Err(error);
        }
        match tokio::time::timeout(Duration::from_secs(60), rx).await {
            Ok(Ok(result)) => result,
            _ => {
                self.pending.lock().await.remove(&id);
                Err(format!("Codex {method} did not acknowledge the request. Its outcome is unknown; do not repeat it without inspecting the task."))
            }
        }
    }
    pub async fn close(&self) {
        #[cfg(unix)]
        unsafe {
            libc::kill(-(self.pid as i32), libc::SIGTERM);
        }
        #[cfg(windows)]
        {
            let _ = Command::new("taskkill")
                .args(["/PID", &self.pid.to_string(), "/T", "/F"])
                .creation_flags(0x08000000)
                .output()
                .await;
        }
        let mut child = self.child.lock().await;
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        #[cfg(unix)]
        unsafe {
            libc::kill(-(self.pid as i32), libc::SIGTERM);
        }
    }
}
