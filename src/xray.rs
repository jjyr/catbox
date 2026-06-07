use crate::profile::{Endpoint, Profile, Server};
use anyhow::{Context, Result, bail};
use rcgen::generate_simple_self_signed;
use reqwest::Client;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use zip::ZipArchive;

#[derive(Debug, Clone)]
pub struct XrayConfigBundle {
    pub config_json: String,
    pub cert_pem: String,
    pub key_pem: String,
}

#[derive(Debug, Clone)]
pub struct SelectedRelease {
    pub tag: String,
    pub asset_name: String,
    pub download_url: String,
    pub digest_url: String,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct CachedXrayAsset {
    pub release: SelectedRelease,
    pub zip_path: PathBuf,
    pub extract_dir: PathBuf,
    pub xray_bin: PathBuf,
    pub geoip: Option<PathBuf>,
    pub geosite: Option<PathBuf>,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

pub fn generate_bundle(
    profile: &Profile,
    server: &Server,
    endpoint: &Endpoint,
) -> Result<XrayConfigBundle> {
    let cert =
        generate_simple_self_signed(vec![server.host.clone(), endpoint.vless.servername.clone()])?;
    let cert_pem = cert.cert.pem();
    let key_pem = cert.key_pair.serialize_pem();
    let config_json = generate_config_json(endpoint)?;
    let _ = profile;
    Ok(XrayConfigBundle {
        config_json,
        cert_pem,
        key_pem,
    })
}

pub fn generate_config_json(endpoint: &Endpoint) -> Result<String> {
    let vless = &endpoint.vless;
    let value = json!({
        "log": { "loglevel": "warning" },
        "inbounds": [{
            "tag": endpoint.name,
            "listen": "0.0.0.0",
            "port": vless.port,
            "protocol": "vless",
            "settings": {
                "clients": [{
                    "id": vless.uuid,
                    "flow": "xtls-rprx-vision",
                    "level": 0,
                    "email": endpoint.name
                }],
                "decryption": "none"
            },
            "streamSettings": {
                "network": "tcp",
                "security": "tls",
                "tlsSettings": {
                    "minVersion": "1.2",
                    "certificates": [{
                        "certificateFile": vless.tls_config.remote_certificate_path,
                        "keyFile": vless.tls_config.remote_key_path
                    }]
                }
            }
        }],
        "outbounds": [
            { "protocol": "freedom", "tag": "direct" },
            { "protocol": "blackhole", "tag": "blocked" }
        ]
    });
    Ok(serde_json::to_string_pretty(&value)?)
}

pub async fn resolve_release(tag: Option<&str>, arch: &str) -> Result<SelectedRelease> {
    let client = Client::builder().user_agent("catbox").build()?;
    let release: GithubRelease = if let Some(tag) = tag {
        client
            .get(format!(
                "https://api.github.com/repos/XTLS/Xray-core/releases/tags/{tag}"
            ))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?
    } else {
        let mut releases: Vec<GithubRelease> = client
            .get("https://api.github.com/repos/XTLS/Xray-core/releases?per_page=1")
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        releases
            .pop()
            .ok_or_else(|| anyhow::anyhow!("no Xray releases returned"))?
    };

    let asset_name = asset_name_for_arch(arch)?;
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == asset_name)
        .with_context(|| format!("release {} has no asset {}", release.tag_name, asset_name))?;
    let dgst_name = format!("{asset_name}.dgst");
    let dgst = release
        .assets
        .iter()
        .find(|asset| asset.name == dgst_name)
        .with_context(|| {
            format!(
                "release {} has no digest sidecar {}",
                release.tag_name, dgst_name
            )
        })?;
    let dgst_text = client
        .get(&dgst.browser_download_url)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let sha256 = parse_sha2_256(&dgst_text)?;

    Ok(SelectedRelease {
        tag: release.tag_name,
        asset_name,
        download_url: asset.browser_download_url.clone(),
        digest_url: dgst.browser_download_url.clone(),
        sha256,
    })
}

pub async fn download_verified(
    release: SelectedRelease,
    cache_dir: &Path,
) -> Result<CachedXrayAsset> {
    let client = Client::builder().user_agent("catbox").build()?;
    let bytes = client
        .get(&release.download_url)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    verify_sha256(&bytes, &release.sha256)?;

    let dir = cache_dir.join("xray").join(&release.tag);
    fs::create_dir_all(&dir)?;
    let zip_path = dir.join(&release.asset_name);
    fs::write(&zip_path, &bytes)?;

    let extract_dir = dir.join("extracted");
    fs::create_dir_all(&extract_dir)?;
    extract_zip(&bytes, &extract_dir)?;
    let xray_bin = extract_dir.join("xray");
    if !xray_bin.exists() {
        bail!("Xray asset did not contain xray binary");
    }
    Ok(CachedXrayAsset {
        release,
        zip_path,
        extract_dir: extract_dir.clone(),
        xray_bin,
        geoip: optional_path(&extract_dir, "geoip.dat"),
        geosite: optional_path(&extract_dir, "geosite.dat"),
    })
}

pub fn asset_name_for_arch(arch: &str) -> Result<String> {
    match arch {
        "x86_64" | "amd64" => Ok("Xray-linux-64.zip".to_string()),
        "aarch64" | "arm64" => Ok("Xray-linux-arm64-v8a.zip".to_string()),
        other => bail!("unsupported remote architecture '{}'", other),
    }
}

pub fn parse_sha2_256(dgst: &str) -> Result<String> {
    for line in dgst.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() == "SHA2-256" {
            let digest = value.trim().to_ascii_lowercase();
            if digest.len() != 64 || !digest.chars().all(|c| c.is_ascii_hexdigit()) {
                bail!("invalid SHA2-256 digest '{}'", digest);
            }
            return Ok(digest);
        }
    }
    bail!("digest sidecar missing SHA2-256 line")
}

pub fn verify_sha256(bytes: &[u8], expected: &str) -> Result<()> {
    let actual = format!("{:x}", Sha256::digest(bytes));
    if actual != expected.to_ascii_lowercase() {
        bail!(
            "Xray asset digest mismatch: expected {}, got {}",
            expected,
            actual
        );
    }
    Ok(())
}

fn extract_zip(bytes: &[u8], target: &Path) -> Result<()> {
    let cursor = Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor)?;
    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        if file.is_dir() {
            continue;
        }
        let Some(name) = file.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out = target.join(name);
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut data = Vec::new();
        file.read_to_end(&mut data)?;
        fs::write(&out, data)?;
        #[cfg(unix)]
        if out.file_name().and_then(|name| name.to_str()) == Some("xray") {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&out, fs::Permissions::from_mode(0o755))?;
        }
    }
    Ok(())
}

fn optional_path(dir: &Path, name: &str) -> Option<PathBuf> {
    let path = dir.join(name);
    path.exists().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_dgst_sha2_256() {
        let dgst = "MD5= a\nSHA1= b\nSHA2-256= 136e822e99e616692550723e8b607cd8858c62a390aea5704938bc27930904ba\n";
        let parsed = parse_sha2_256(dgst).unwrap();
        assert_eq!(
            parsed,
            "136e822e99e616692550723e8b607cd8858c62a390aea5704938bc27930904ba"
        );
    }

    #[test]
    fn generated_xray_config_uses_tls_not_reality() {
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
        let json = generate_config_json(endpoint).unwrap();
        assert!(json.contains("\"security\": \"tls\""));
        assert!(json.contains("\"flow\": \"xtls-rprx-vision\""));
        assert!(!json.contains("realitySettings"));
    }
}
