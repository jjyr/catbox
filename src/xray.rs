use crate::profile::{Endpoint, Profile, Server};
use anyhow::{Context, Result, bail};
use rcgen::generate_simple_self_signed;
use serde::Deserialize;
use serde_json::json;

#[derive(Debug, Clone)]
pub struct XrayConfigBundle {
    pub config_json: String,
    pub cert_pem: String,
    pub key_pem: String,
}

#[derive(Debug, Clone)]
pub struct ReleaseAsset {
    pub tag: String,
    pub asset_name: String,
    pub download_url: String,
    pub digest_url: String,
}

#[derive(Debug, Clone)]
pub struct SelectedRelease {
    pub tag: String,
    pub asset_name: String,
    pub download_url: String,
    pub digest_url: String,
    pub sha256: String,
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
    let mut client = json!({
        "id": vless.uuid,
        "level": 0,
        "email": endpoint.name
    });
    if !vless.flow.is_empty() {
        client["flow"] = json!(&vless.flow);
    }
    let value = json!({
        "log": { "loglevel": "warning" },
        "inbounds": [{
            "tag": endpoint.name,
            "listen": "0.0.0.0",
            "port": vless.port,
            "protocol": "vless",
            "settings": {
                "clients": [client],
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

pub fn release_metadata_url(tag: Option<&str>) -> String {
    match tag {
        Some(tag) => format!("https://api.github.com/repos/XTLS/Xray-core/releases/tags/{tag}"),
        None => "https://api.github.com/repos/XTLS/Xray-core/releases?per_page=1".to_string(),
    }
}

pub fn select_release_asset(metadata: &str, tag: Option<&str>, arch: &str) -> Result<ReleaseAsset> {
    let release = if tag.is_some() {
        serde_json::from_str::<GithubRelease>(metadata).context("parse Xray release metadata")?
    } else {
        let mut releases =
            serde_json::from_str::<Vec<GithubRelease>>(metadata).context("parse Xray releases")?;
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

    Ok(ReleaseAsset {
        tag: release.tag_name,
        asset_name,
        download_url: asset.browser_download_url.clone(),
        digest_url: dgst.browser_download_url.clone(),
    })
}

impl ReleaseAsset {
    pub fn with_sha256(self, sha256: String) -> SelectedRelease {
        SelectedRelease {
            tag: self.tag,
            asset_name: self.asset_name,
            download_url: self.download_url,
            digest_url: self.digest_url,
            sha256,
        }
    }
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
    fn select_latest_release_asset() {
        let metadata = r#"[{
            "tag_name": "v1.2.3",
            "assets": [
                {
                    "name": "Xray-linux-64.zip",
                    "browser_download_url": "https://example.com/Xray-linux-64.zip"
                },
                {
                    "name": "Xray-linux-64.zip.dgst",
                    "browser_download_url": "https://example.com/Xray-linux-64.zip.dgst"
                }
            ]
        }]"#;

        let release = select_release_asset(metadata, None, "x86_64").unwrap();

        assert_eq!(release.tag, "v1.2.3");
        assert_eq!(release.asset_name, "Xray-linux-64.zip");
        assert_eq!(
            release.download_url,
            "https://example.com/Xray-linux-64.zip"
        );
        assert_eq!(
            release.digest_url,
            "https://example.com/Xray-linux-64.zip.dgst"
        );
    }

    #[test]
    fn generated_xray_config_uses_tls_without_vision_by_default() {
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
        assert!(!json.contains("\"flow\""));
        assert!(!json.contains("realitySettings"));
    }
}
