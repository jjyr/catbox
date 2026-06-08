use anyhow::{Context, Result, anyhow, bail};
use directories::BaseDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
    pub default_server: Option<String>,
    pub default_endpoint: Option<String>,
    pub local: LocalConfig,
    #[serde(default)]
    pub servers: Vec<Server>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalConfig {
    pub runtime: String,
    pub mixed_port: u16,
    pub api_addr: String,
    pub mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub host: String,
    pub ssh_user: String,
    pub ssh_port: u16,
    pub remote: RemoteConfig,
    pub status: ServerStatus,
    #[serde(default)]
    pub endpoints: Vec<Endpoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteConfig {
    pub provider: String,
    pub service_name: String,
    pub install_dir: String,
    pub config_path: String,
    pub marker_path: String,
    pub xray_release: Option<XrayReleaseState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XrayReleaseState {
    pub tag: String,
    pub asset: String,
    pub asset_digest: String,
    pub download_url: String,
    pub installed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerStatus {
    pub ssh: String,
    pub install: String,
    pub service: String,
    pub last_checked_at: String,
    pub ping_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Endpoint {
    pub id: String,
    pub name: String,
    pub protocol: String,
    pub enabled: bool,
    pub vless: VlessEndpoint,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VlessEndpoint {
    pub server: String,
    pub port: u16,
    pub uuid: String,
    pub network: String,
    pub tls: bool,
    pub servername: String,
    pub skip_cert_verify: bool,
    pub udp: bool,
    pub flow: String,
    pub client_fingerprint: Option<String>,
    pub tls_config: TlsEndpointConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TlsEndpointConfig {
    pub mode: String,
    pub remote_certificate_path: String,
    pub remote_key_path: String,
}

#[derive(Debug, Clone)]
pub struct ResolvedEndpoint {
    pub profile: Profile,
    pub server: Server,
    pub endpoint: Endpoint,
    pub profile_path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn open_default() -> Result<Self> {
        let root = match std::env::var_os("CATBOX_HOME") {
            Some(path) => PathBuf::from(path),
            None => BaseDirs::new()
                .ok_or_else(|| anyhow!("cannot locate home directory"))?
                .home_dir()
                .join(".catbox"),
        };
        let store = Self { root };
        store.ensure_layout()?;
        Ok(store)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn profiles_dir(&self) -> PathBuf {
        self.root.join("profiles")
    }

    pub fn generated_dir(&self) -> PathBuf {
        self.root.join("generated")
    }

    pub fn runtime_dir(&self) -> PathBuf {
        self.root.join("runtime")
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.root.join("cache")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    pub fn exports_dir(&self) -> PathBuf {
        self.root.join("exports")
    }

    pub fn ensure_layout(&self) -> Result<()> {
        create_dir_private(&self.root)?;
        for path in [
            self.profiles_dir(),
            self.generated_dir(),
            self.runtime_dir(),
            self.cache_dir(),
            self.logs_dir(),
            self.exports_dir(),
        ] {
            create_dir_private(path)?;
        }
        Ok(())
    }

    pub fn load_profiles(&self) -> Result<Vec<(Profile, PathBuf)>> {
        let mut profiles = Vec::new();
        for entry in fs::read_dir(self.profiles_dir()).context("read profiles directory")? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("toml") {
                continue;
            }
            let text = fs::read_to_string(&path)
                .with_context(|| format!("read profile {}", path.display()))?;
            let profile: Profile = toml::from_str(&text)
                .with_context(|| format!("parse profile {}", path.display()))?;
            profile.validate()?;
            profiles.push((profile, path));
        }
        profiles.sort_by(|a, b| a.0.name.cmp(&b.0.name));
        Ok(profiles)
    }

    pub fn save_profile(&self, profile: &mut Profile) -> Result<PathBuf> {
        profile.updated_at = now_rfc3339()?;
        profile.validate()?;
        let path = self.profiles_dir().join(format!("{}.toml", profile.id));
        let text = toml::to_string_pretty(profile)?;
        write_private(&path, text.as_bytes())?;
        Ok(path)
    }

    pub fn delete_profile(&self, profile: &Profile, profile_path: &Path) -> Result<()> {
        if profile_path.exists() {
            fs::remove_file(profile_path)
                .with_context(|| format!("remove profile {}", profile_path.display()))?;
        }
        let generated = self.generated_dir().join(&profile.id);
        if generated.exists() {
            fs::remove_dir_all(&generated)
                .with_context(|| format!("remove generated configs {}", generated.display()))?;
        }
        Ok(())
    }

    pub fn generated_profile_dir(&self, profile: &Profile, server: &Server) -> PathBuf {
        self.generated_dir().join(&profile.id).join(&server.id)
    }

    pub fn write_generated(
        &self,
        profile: &Profile,
        server: &Server,
        meow_yaml: &str,
        xray_json: &str,
    ) -> Result<(PathBuf, PathBuf)> {
        let dir = self.generated_profile_dir(profile, server);
        create_dir_private(&dir)?;
        let meow_path = dir.join("meow-client.yaml");
        let xray_path = dir.join("xray-server.json");
        write_private(&meow_path, meow_yaml.as_bytes())?;
        write_private(&xray_path, xray_json.as_bytes())?;
        Ok((meow_path, xray_path))
    }

    pub fn resolve_endpoint(&self, selector: Option<&str>) -> Result<ResolvedEndpoint> {
        let profiles = self.load_profiles()?;
        if profiles.is_empty() {
            bail!("no profiles found under {}", self.profiles_dir().display());
        }

        let selector = selector.unwrap_or("");
        let mut matches = Vec::new();

        for (profile, path) in profiles {
            for server in &profile.servers {
                for endpoint in &server.endpoints {
                    let default_match = selector.is_empty()
                        && profile.default_server.as_deref() == Some(&server.id)
                        && profile.default_endpoint.as_deref() == Some(&endpoint.id);
                    let profile_match =
                        profile.name == selector || profile.id.starts_with(selector);
                    let server_match = server.name == selector
                        || server.host == selector
                        || server.id.starts_with(selector);
                    let endpoint_match =
                        endpoint.name == selector || endpoint.id.starts_with(selector);
                    let path_match = selector
                        == format!("{}/{}/{}", profile.name, server.name, endpoint.name)
                        || selector == format!("{}/{}", server.name, endpoint.name);

                    if default_match
                        || (!selector.is_empty()
                            && (profile_match || server_match || endpoint_match || path_match))
                    {
                        matches.push(ResolvedEndpoint {
                            profile: profile.clone(),
                            server: server.clone(),
                            endpoint: endpoint.clone(),
                            profile_path: path.clone(),
                        });
                    }
                }
            }
        }

        if matches.is_empty() {
            bail!(
                "selector '{}' did not match any profile, server, endpoint, host, or id",
                selector
            );
        }
        if matches.len() > 1 {
            let candidates = matches
                .iter()
                .map(|m| format!("{}/{}/{}", m.profile.name, m.server.name, m.endpoint.name))
                .collect::<Vec<_>>()
                .join(", ");
            bail!("selector '{}' is ambiguous: {}", selector, candidates);
        }
        Ok(matches.remove(0))
    }
}

impl Profile {
    pub fn new(
        name: String,
        host: String,
        ssh_user: String,
        ssh_port: u16,
        vless_port: u16,
        mixed_port: u16,
        api_port: u16,
    ) -> Result<Self> {
        let now = now_rfc3339()?;
        let profile_id = Uuid::new_v4().to_string();
        let server_id = Uuid::new_v4().to_string();
        let endpoint_id = Uuid::new_v4().to_string();
        let uuid = Uuid::new_v4().to_string();

        Ok(Self {
            schema_version: 1,
            id: profile_id,
            name: name.clone(),
            created_at: now.clone(),
            updated_at: now,
            default_server: Some(server_id.clone()),
            default_endpoint: Some(endpoint_id.clone()),
            local: LocalConfig {
                runtime: "meow-rs".to_string(),
                mixed_port,
                api_addr: format!("127.0.0.1:{api_port}"),
                mode: "rule".to_string(),
            },
            servers: vec![Server {
                id: server_id,
                name,
                host: host.clone(),
                ssh_user,
                ssh_port,
                remote: RemoteConfig {
                    provider: "xray-core".to_string(),
                    service_name: "catbox-xray".to_string(),
                    install_dir: "/opt/catbox/xray".to_string(),
                    config_path: "/usr/local/etc/catbox-xray/config.json".to_string(),
                    marker_path: "/opt/catbox/state/server.json".to_string(),
                    xray_release: None,
                },
                status: ServerStatus {
                    ssh: "unknown".to_string(),
                    install: "not-initialized".to_string(),
                    service: "unknown".to_string(),
                    last_checked_at: String::new(),
                    ping_ms: None,
                },
                endpoints: vec![Endpoint {
                    id: endpoint_id,
                    name: "vless-main".to_string(),
                    protocol: "vless".to_string(),
                    enabled: true,
                    vless: VlessEndpoint {
                        server: host.clone(),
                        port: vless_port,
                        uuid,
                        network: "tcp".to_string(),
                        tls: true,
                        servername: host,
                        skip_cert_verify: true,
                        udp: true,
                        flow: String::new(),
                        client_fingerprint: None,
                        tls_config: TlsEndpointConfig {
                            mode: "self-signed".to_string(),
                            remote_certificate_path: "/usr/local/etc/catbox-xray/certs/server.crt"
                                .to_string(),
                            remote_key_path: "/usr/local/etc/catbox-xray/certs/server.key"
                                .to_string(),
                        },
                    },
                }],
            }],
        })
    }

    pub fn validate(&self) -> Result<()> {
        if self.schema_version != 1 {
            bail!("unsupported profile schema_version {}", self.schema_version);
        }
        if self.servers.is_empty() {
            bail!("profile '{}' has no servers", self.name);
        }
        for server in &self.servers {
            if server.remote.provider != "xray-core" {
                bail!("unsupported remote provider '{}'", server.remote.provider);
            }
            if server.endpoints.is_empty() {
                bail!("server '{}' has no endpoints", server.name);
            }
            for endpoint in &server.endpoints {
                if endpoint.protocol != "vless" {
                    bail!("unsupported endpoint protocol '{}'", endpoint.protocol);
                }
                if !endpoint.vless.flow.is_empty() && endpoint.vless.flow != "xtls-rprx-vision" {
                    bail!(
                        "endpoint '{}' has unsupported VLESS flow '{}'",
                        endpoint.name,
                        endpoint.vless.flow
                    );
                }
                if !endpoint.vless.tls {
                    bail!("endpoint '{}' must enable tls", endpoint.name);
                }
            }
        }
        Ok(())
    }
}

pub fn now_rfc3339() -> Result<String> {
    Ok(OffsetDateTime::now_utc().format(&Rfc3339)?)
}

pub fn generated_alias() -> String {
    const LEFT: &[&str] = &[
        "quiet", "blue", "silver", "swift", "plain", "north", "bright", "small",
    ];
    const RIGHT: &[&str] = &[
        "forest", "node", "river", "stone", "field", "gate", "cloud", "path",
    ];
    let id = Uuid::new_v4().to_string();
    let bytes = id.as_bytes();
    let a = bytes[0] as usize % LEFT.len();
    let b = bytes[1] as usize % RIGHT.len();
    let suffix = &id[..4];
    format!("{}-{}-{}", LEFT[a], RIGHT[b], suffix)
}

pub fn create_dir_private<P: AsRef<Path>>(path: P) -> Result<()> {
    fs::create_dir_all(path.as_ref())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path.as_ref(), fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

pub fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        create_dir_private(parent)?;
    }
    fs::write(path, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_new_validates() {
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
        profile.validate().unwrap();
        assert!(profile.servers[0].endpoints[0].vless.flow.is_empty());
    }
}
