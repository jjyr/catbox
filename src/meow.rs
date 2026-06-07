use crate::profile::{Endpoint, Profile, Store, write_private};
use anyhow::{Context, Result};
use dashmap::DashMap;
use meow_api::ApiServer;
use meow_api::log_stream::{LogBroadcastLayer, LogMessage};
use meow_config::proxy_provider::ProxyProvider;
use meow_dns::DnsServer;
use meow_listener::{MixedListener, SnifferRuntime};
use meow_tunnel::Tunnel;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Once, OnceLock};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tokio::time::{Duration, Instant};
use tracing::{error, info};
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::prelude::*;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeOwner {
    Cli,
    Tui,
    Daemon,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveRuntime {
    pub profile_id: String,
    pub server_id: String,
    pub endpoint_id: String,
    pub config_path: PathBuf,
    pub owner: RuntimeOwner,
    pub owner_pid: u32,
    pub api_addr: String,
    pub mixed_addr: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeSnapshot {
    pub active: Option<ActiveRuntime>,
    pub upload_bytes: i64,
    pub download_bytes: i64,
    pub active_connections: usize,
}

pub struct EmbeddedRuntime {
    active: ActiveRuntime,
    tunnel: Tunnel,
    handles: Vec<JoinHandle<()>>,
}

impl EmbeddedRuntime {
    pub fn active(&self) -> &ActiveRuntime {
        &self.active
    }

    pub fn snapshot(&self) -> RuntimeSnapshot {
        let stats = self.tunnel.statistics();
        let (upload_bytes, download_bytes) = stats.snapshot();
        RuntimeSnapshot {
            active: Some(self.active.clone()),
            upload_bytes,
            download_bytes,
            active_connections: stats.active_connection_count(),
        }
    }

    pub async fn stop(self, store: &Store) -> Result<ActiveRuntime> {
        let active = self.active.clone();
        self.tunnel.statistics().close_all_connections();
        for handle in self.handles {
            handle.abort();
            let _ = handle.await;
        }
        clear_active(&store.runtime_dir())?;
        Ok(active)
    }
}

pub fn generate_config(profile: &Profile, endpoint: &Endpoint) -> String {
    let vless = &endpoint.vless;
    let fingerprint = vless
        .client_fingerprint
        .as_ref()
        .map(|value| format!("    client-fingerprint: {value}\n"))
        .unwrap_or_default();
    let flow = if vless.flow.is_empty() {
        String::new()
    } else {
        format!("    flow: {}\n", vless.flow)
    };

    format!(
        r#"mixed-port: {mixed_port}
external-controller: {api_addr}

proxies:
  - name: {name}
    type: vless
    server: {server}
    port: {port}
    uuid: {uuid}
    network: {network}
    tls: true
{flow}    servername: {servername}
    skip-cert-verify: {skip_cert_verify}
{fingerprint}    udp: {udp}

proxy-groups:
  - name: Proxy
    type: select
    proxies:
      - {name}
      - DIRECT

rules:
  - MATCH,Proxy
"#,
        mixed_port = profile.local.mixed_port,
        api_addr = profile.local.api_addr,
        name = endpoint.name,
        server = vless.server,
        port = vless.port,
        uuid = vless.uuid,
        network = vless.network,
        flow = flow,
        servername = vless.servername,
        skip_cert_verify = vless.skip_cert_verify,
        fingerprint = fingerprint,
        udp = vless.udp,
    )
}

pub async fn validate_config_path(config_path: &Path) -> Result<()> {
    install_crypto_provider();
    let config_path = path_to_str(config_path)?;
    meow_config::load_config(config_path)
        .await
        .with_context(|| format!("validate meow config {}", config_path))?;
    Ok(())
}

pub async fn start_runtime(
    config_path: &Path,
    store: &Store,
    profile: &Profile,
    server_id: &str,
    endpoint: &Endpoint,
    owner: RuntimeOwner,
) -> Result<EmbeddedRuntime> {
    install_crypto_provider();
    install_tracing_subscriber();

    let config_path_str = path_to_str(config_path)?.to_string();
    let config = meow_config::load_config(&config_path_str)
        .await
        .with_context(|| format!("load meow config {}", config_path.display()))?;

    let raw_config = Arc::new(RwLock::new(config.raw.clone()));
    let proxy_providers: Arc<DashMap<String, Arc<ProxyProvider>>> = {
        let map = DashMap::new();
        for (name, provider) in config.proxy_providers {
            map.insert(name, provider);
        }
        Arc::new(map)
    };
    let rule_providers = Arc::new(RwLock::new(config.rule_providers));
    let resolver = Arc::clone(&config.dns.resolver);
    let tunnel = Tunnel::new(Arc::clone(&resolver));
    tunnel.set_mode(config.general.mode);
    tunnel.update_rules(config.rules);
    tunnel.update_proxies(config.proxies);

    let mut handles = Vec::new();
    handles.push(meow_tunnel::udp::spawn_nat_sweeper(
        &tunnel.inner().nat_table,
        meow_tunnel::udp::DEFAULT_UDP_IDLE,
        meow_tunnel::udp::DEFAULT_SWEEP_INTERVAL,
    ));

    if let Some(listen_addr) = config.dns.listen_addr {
        let dns_server = DnsServer::new(resolver, listen_addr);
        handles.push(tokio::spawn(async move {
            if let Err(err) = dns_server.run().await {
                error!("DNS server error: {}", err);
            }
        }));
    }

    if let Some(api_addr) = config.api.external_controller {
        let api_server = ApiServer::new(
            tunnel.clone(),
            api_addr,
            config.api.secret.clone(),
            config_path_str.clone(),
            Arc::clone(&raw_config),
            log_broadcast_tx().clone(),
            Arc::clone(&proxy_providers),
            Arc::clone(&rule_providers),
            config.listeners.named.clone(),
        );
        handles.push(tokio::spawn(async move {
            if let Err(err) = api_server.run().await {
                error!("API server error: {}", err);
            }
        }));
    }

    let sniffer_runtime = Arc::new(SnifferRuntime::new(config.sniffer));
    for listener_config in config.listeners.named {
        let addr: SocketAddr = format!("{}:{}", listener_config.listen, listener_config.port)
            .parse()
            .with_context(|| {
                format!(
                    "parse listener address {}:{}",
                    listener_config.listen, listener_config.port
                )
            })?;
        let listener = MixedListener::new(tunnel.clone(), addr, listener_config.name.clone())
            .with_sniffer(Arc::clone(&sniffer_runtime))
            .with_auth(Arc::clone(&config.auth))
            .with_max_connections(listener_config.max_connections);
        handles.push(tokio::spawn(async move {
            if let Err(err) = listener.run().await {
                error!("listener error: {}", err);
            }
        }));
    }

    let active = ActiveRuntime {
        profile_id: profile.id.clone(),
        server_id: server_id.to_string(),
        endpoint_id: endpoint.id.clone(),
        config_path: config_path.to_path_buf(),
        owner,
        owner_pid: std::process::id(),
        api_addr: profile.local.api_addr.clone(),
        mixed_addr: format!("127.0.0.1:{}", profile.local.mixed_port),
    };
    write_active(&store.runtime_dir(), &active)?;
    info!("catbox embedded meow runtime started");

    Ok(EmbeddedRuntime {
        active,
        tunnel,
        handles,
    })
}

pub fn inactive_snapshot() -> RuntimeSnapshot {
    RuntimeSnapshot {
        active: None,
        upload_bytes: 0,
        download_bytes: 0,
        active_connections: 0,
    }
}

pub async fn wait_until_ready(active: &ActiveRuntime, timeout: Duration) -> Result<()> {
    let deadline = Instant::now() + timeout;
    loop {
        match (
            tokio::net::TcpStream::connect(&active.api_addr).await,
            tokio::net::TcpStream::connect(&active.mixed_addr).await,
        ) {
            (Ok(_), Ok(_)) => return Ok(()),
            (api, mixed) => {
                let message = format!(
                    "api={}; mixed={}",
                    conn_result_message(api),
                    conn_result_message(mixed)
                );
                if Instant::now() >= deadline {
                    anyhow::bail!("embedded meow runtime did not become ready: {}", message);
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

pub fn read_active(runtime_dir: &Path) -> Result<Option<ActiveRuntime>> {
    let path = runtime_dir.join("active.json");
    if !path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path)?;
    let active: ActiveRuntime = serde_json::from_str(&text)?;
    Ok(Some(active))
}

pub fn write_active(runtime_dir: &Path, active: &ActiveRuntime) -> Result<()> {
    std::fs::create_dir_all(runtime_dir)?;
    write_private(
        &runtime_dir.join("active.json"),
        serde_json::to_vec_pretty(active)?.as_slice(),
    )?;
    Ok(())
}

pub fn clear_active(runtime_dir: &Path) -> Result<()> {
    let active_path = runtime_dir.join("active.json");
    if active_path.exists() {
        std::fs::remove_file(active_path)?;
    }
    Ok(())
}

fn conn_result_message(result: std::io::Result<tokio::net::TcpStream>) -> String {
    match result {
        Ok(_) => "ok".to_string(),
        Err(err) => err.to_string(),
    }
}

fn path_to_str(path: &Path) -> Result<&str> {
    path.to_str()
        .with_context(|| format!("path is not valid UTF-8: {}", path.display()))
}

fn install_crypto_provider() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

fn log_broadcast_tx() -> &'static broadcast::Sender<LogMessage> {
    static TX: OnceLock<broadcast::Sender<LogMessage>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, _) = broadcast::channel(128);
        tx
    })
}

fn install_tracing_subscriber() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let log_layer = LogBroadcastLayer {
            tx: log_broadcast_tx().clone(),
        }
        .with_filter(LevelFilter::TRACE);
        let fmt_layer = tracing_subscriber::fmt::layer().with_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        );
        let _ = tracing_subscriber::registry()
            .with(fmt_layer)
            .with(log_layer)
            .try_init();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::Profile;

    #[test]
    fn generated_meow_config_uses_tls_without_vision_by_default() {
        let profile = Profile::new(
            "blue-node".to_string(),
            "203.0.113.10".to_string(),
            "root".to_string(),
            22,
            443,
            17890,
            19090,
        )
        .unwrap();
        let endpoint = &profile.servers[0].endpoints[0];
        let yaml = generate_config(&profile, endpoint);
        assert!(!yaml.contains("flow: xtls-rprx-vision"));
        assert!(yaml.contains("tls: true"));
        assert!(yaml.contains("skip-cert-verify: true"));
        assert!(!yaml.contains("reality-opts"));
    }
}
