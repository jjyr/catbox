use crate::meow::{self, ActiveRuntime, EmbeddedRuntime, RuntimeOwner, RuntimeSnapshot};
use crate::profile::{Store, write_private};
use crate::xray;
use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

const SOCKET_NAME: &str = "catbox-daemon.sock";
const PID_NAME: &str = "catbox-daemon.pid";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DaemonRequest {
    Connect { selector: Option<String> },
    Disconnect { selector: Option<String> },
    Status,
    Shutdown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonResponse {
    pub ok: bool,
    pub message: String,
    pub status: RuntimeSnapshot,
}

pub async fn run_foreground() -> Result<()> {
    let store = Store::open_default()?;
    let socket_path = socket_path(&store);
    prepare_socket(&socket_path).await?;
    write_private(&pid_path(&store), std::process::id().to_string().as_bytes())?;

    let listener = UnixListener::bind(&socket_path)
        .with_context(|| format!("bind daemon socket {}", socket_path.display()))?;
    let mut state = DaemonState::new(store);

    loop {
        let (stream, _) = listener.accept().await?;
        let should_exit = handle_stream(stream, &mut state).await?;
        if should_exit {
            break;
        }
    }

    state.stop_runtime().await?;
    cleanup_files(&state.store);
    Ok(())
}

pub async fn ensure_running(store: &Store) -> Result<()> {
    if request(store, DaemonRequest::Status).await.is_ok() {
        return Ok(());
    }

    start_background(store)?;
    let mut last_error = None;
    for _ in 0..30 {
        match request(store, DaemonRequest::Status).await {
            Ok(_) => return Ok(()),
            Err(err) => last_error = Some(err),
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err(last_error.unwrap_or_else(|| anyhow!("daemon did not become ready")))
}

pub async fn request(store: &Store, request: DaemonRequest) -> Result<DaemonResponse> {
    let socket_path = socket_path(store);
    let mut stream = UnixStream::connect(&socket_path)
        .await
        .with_context(|| format!("connect daemon socket {}", socket_path.display()))?;
    let mut payload = serde_json::to_vec(&request)?;
    payload.push(b'\n');
    stream.write_all(&payload).await?;
    stream.flush().await?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).await?;
    if line.trim().is_empty() {
        bail!("daemon returned an empty response");
    }
    let response: DaemonResponse = serde_json::from_str(&line)?;
    Ok(response)
}

pub fn socket_path(store: &Store) -> PathBuf {
    store.runtime_dir().join(SOCKET_NAME)
}

fn pid_path(store: &Store) -> PathBuf {
    store.runtime_dir().join(PID_NAME)
}

async fn prepare_socket(path: &Path) -> Result<()> {
    if path.exists() {
        match UnixStream::connect(path).await {
            Ok(_) => bail!("catbox daemon is already running"),
            Err(_) => std::fs::remove_file(path)
                .with_context(|| format!("remove stale daemon socket {}", path.display()))?,
        }
    }
    Ok(())
}

fn start_background(store: &Store) -> Result<()> {
    std::fs::create_dir_all(store.runtime_dir())?;
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(store.runtime_dir().join("daemon.log"))?;
    let err = log.try_clone()?;
    let exe = std::env::current_exe()?;
    std::process::Command::new(exe)
        .arg("daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(err))
        .spawn()
        .context("start catbox daemon")?;
    Ok(())
}

async fn handle_stream(stream: UnixStream, state: &mut DaemonState) -> Result<bool> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).await?;
    let request: DaemonRequest = serde_json::from_str(line.trim())?;
    let (response, should_exit) = state.handle(request).await;
    let mut stream = reader.into_inner();
    let mut payload = serde_json::to_vec(&response)?;
    payload.push(b'\n');
    stream.write_all(&payload).await?;
    stream.flush().await?;
    Ok(should_exit)
}

struct DaemonState {
    store: Store,
    runtime: Option<EmbeddedRuntime>,
}

impl DaemonState {
    fn new(store: Store) -> Self {
        Self {
            store,
            runtime: None,
        }
    }

    async fn handle(&mut self, request: DaemonRequest) -> (DaemonResponse, bool) {
        match request {
            DaemonRequest::Connect { selector } => (self.connect(selector).await, false),
            DaemonRequest::Disconnect { selector } => (self.disconnect(selector).await, false),
            DaemonRequest::Status => (self.ok("daemon running"), false),
            DaemonRequest::Shutdown => (self.disconnect(None).await, true),
        }
    }

    async fn connect(&mut self, selector: Option<String>) -> DaemonResponse {
        let result = async {
            let resolved = self.store.resolve_endpoint(selector.as_deref())?;
            let yaml = meow::generate_config(&resolved.profile, &resolved.endpoint);
            let (meow_path, _) = self.store.write_generated(
                &resolved.profile,
                &resolved.server,
                &yaml,
                &xray::generate_config_json(&resolved.endpoint)?,
            )?;
            meow::validate_config_path(&meow_path).await?;
            self.stop_runtime().await?;
            let runtime = meow::start_runtime(
                &meow_path,
                &self.store,
                &resolved.profile,
                &resolved.server.id,
                &resolved.endpoint,
                RuntimeOwner::Daemon,
            )
            .await?;
            let active = runtime.active().clone();
            if let Err(err) = meow::wait_until_ready(&active, Duration::from_secs(5)).await {
                let _ = runtime.stop(&self.store).await;
                return Err(err);
            }
            self.runtime = Some(runtime);
            Ok::<ActiveRuntime, anyhow::Error>(active)
        }
        .await;

        match result {
            Ok(active) => self.ok(format!(
                "connected: {} mixed={}",
                active.endpoint_id, active.mixed_addr
            )),
            Err(err) => self.err(err.to_string()),
        }
    }

    async fn disconnect(&mut self, selector: Option<String>) -> DaemonResponse {
        if let (Some(runtime), Some(selector)) = (&self.runtime, selector.as_deref()) {
            match self.store.resolve_endpoint(Some(selector)) {
                Ok(resolved) => {
                    let active = runtime.active();
                    if active.profile_id != resolved.profile.id
                        || active.server_id != resolved.server.id
                        || active.endpoint_id != resolved.endpoint.id
                    {
                        return self.err(format!(
                            "active runtime does not match selector '{selector}'"
                        ));
                    }
                }
                Err(err) => return self.err(err.to_string()),
            }
        }

        match self.stop_runtime().await {
            Ok(Some(active)) => self.ok(format!("disconnected: stopped pid {}", active.owner_pid)),
            Ok(None) => self.ok("disconnected: no active catbox runtime"),
            Err(err) => self.err(err.to_string()),
        }
    }

    async fn stop_runtime(&mut self) -> Result<Option<ActiveRuntime>> {
        let Some(runtime) = self.runtime.take() else {
            return Ok(None);
        };
        let active = runtime.stop(&self.store).await?;
        Ok(Some(active))
    }

    fn ok(&self, message: impl Into<String>) -> DaemonResponse {
        DaemonResponse {
            ok: true,
            message: message.into(),
            status: self.snapshot(),
        }
    }

    fn err(&self, message: impl Into<String>) -> DaemonResponse {
        DaemonResponse {
            ok: false,
            message: message.into(),
            status: self.snapshot(),
        }
    }

    fn snapshot(&self) -> RuntimeSnapshot {
        self.runtime
            .as_ref()
            .map(EmbeddedRuntime::snapshot)
            .unwrap_or_else(meow::inactive_snapshot)
    }
}

fn cleanup_files(store: &Store) {
    let _ = std::fs::remove_file(socket_path(store));
    let _ = std::fs::remove_file(pid_path(store));
    let _ = meow::clear_active(&store.runtime_dir());
}
