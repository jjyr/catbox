use crate::profile::{Profile, Server};
use crate::xray::{CachedXrayAsset, XrayConfigBundle};
use anyhow::{Context, Result, bail};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone)]
pub struct SshTarget {
    pub user: String,
    pub host: String,
    pub port: u16,
}

impl SshTarget {
    pub fn parse(input: &str) -> Result<Self> {
        let (user, rest) = match input.split_once('@') {
            Some((user, rest)) => (user.to_string(), rest),
            None => ("root".to_string(), input),
        };
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) => {
                (host.to_string(), port.parse::<u16>()?)
            }
            _ => (rest.to_string(), 22),
        };
        if host.is_empty() {
            bail!("ssh target host is empty");
        }
        Ok(Self { user, host, port })
    }

    pub fn destination(&self) -> String {
        format!("{}@{}", self.user, self.host)
    }
}

#[derive(Debug, Clone)]
pub struct RemoteInstaller {
    target: SshTarget,
}

impl RemoteInstaller {
    pub fn new(target: SshTarget) -> Self {
        Self { target }
    }

    pub fn probe_arch(&self) -> Result<String> {
        let output = self.ssh_output("uname -m")?;
        Ok(output.trim().to_string())
    }

    pub fn install(
        &self,
        profile: &Profile,
        server: &Server,
        asset: &CachedXrayAsset,
        bundle: &XrayConfigBundle,
        staging_dir: &Path,
    ) -> Result<()> {
        let release_dir = format!("/opt/catbox/xray/releases/{}", asset.release.tag);
        self.ssh_checked(&format!(
            "{} mkdir -p {} /opt/catbox/state /usr/local/etc/catbox-xray/certs",
            self.sudo(),
            shell_quote(&release_dir)
        ))?;

        self.install_local_file(&asset.xray_bin, &format!("{release_dir}/xray"), "0755")?;
        if let Some(path) = &asset.geoip {
            self.install_local_file(path, &format!("{release_dir}/geoip.dat"), "0644")?;
        }
        if let Some(path) = &asset.geosite {
            self.install_local_file(path, &format!("{release_dir}/geosite.dat"), "0644")?;
        }

        let config_path = staging_dir.join("config.json");
        let cert_path = staging_dir.join("server.crt");
        let key_path = staging_dir.join("server.key");
        std::fs::write(&config_path, &bundle.config_json)?;
        std::fs::write(&cert_path, &bundle.cert_pem)?;
        std::fs::write(&key_path, &bundle.key_pem)?;

        self.install_local_file(
            &config_path,
            "/usr/local/etc/catbox-xray/config.json",
            "0600",
        )?;
        self.install_local_file(
            &cert_path,
            "/usr/local/etc/catbox-xray/certs/server.crt",
            "0644",
        )?;
        self.install_local_file(
            &key_path,
            "/usr/local/etc/catbox-xray/certs/server.key",
            "0600",
        )?;

        let unit_path = staging_dir.join("catbox-xray.service");
        std::fs::write(&unit_path, systemd_unit())?;
        self.install_local_file(
            &unit_path,
            "/etc/systemd/system/catbox-xray.service",
            "0644",
        )?;

        let marker = json!({
            "schema_version": 1,
            "managed_by": "catbox",
            "server_id": server.id,
            "profile_id": profile.id,
            "service_name": "catbox-xray",
            "config_path": "/usr/local/etc/catbox-xray/config.json",
            "current_release": asset.release.tag,
            "asset_sha2_256": asset.release.sha256,
        });
        let marker_path = staging_dir.join("server.json");
        std::fs::write(&marker_path, serde_json::to_vec_pretty(&marker)?)?;
        self.install_local_file(&marker_path, "/opt/catbox/state/server.json", "0600")?;

        self.ssh_checked(&format!(
            "{} ln -sfn {} /opt/catbox/xray/current && {} systemctl daemon-reload && {} systemctl enable catbox-xray && {} systemctl restart catbox-xray",
            self.sudo(),
            shell_quote(&release_dir),
            self.sudo(),
            self.sudo(),
            self.sudo()
        ))?;
        self.ssh_checked(&format!("{} systemctl is-active catbox-xray", self.sudo()))?;
        Ok(())
    }

    pub fn remote_status(&self) -> Result<String> {
        self.ssh_output(
            "test -f /opt/catbox/state/server.json && systemctl is-active catbox-xray || true",
        )
    }

    fn install_local_file(&self, local: &Path, remote: &str, mode: &str) -> Result<()> {
        let tmp_name = format!(
            "/tmp/catbox-{}",
            local
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("upload")
        );
        self.scp(local, &tmp_name)?;
        let command = format!(
            "{} install -D -m {} {} {} && rm -f {}",
            self.sudo(),
            shell_quote(mode),
            shell_quote(&tmp_name),
            shell_quote(remote),
            shell_quote(&tmp_name)
        );
        self.ssh_checked(&command)
    }

    fn scp(&self, local: &Path, remote: &str) -> Result<()> {
        let status = Command::new("scp")
            .arg("-P")
            .arg(self.target.port.to_string())
            .arg(local)
            .arg(format!("{}:{}", self.target.destination(), remote))
            .status()
            .with_context(|| format!("scp {} to {}", local.display(), remote))?;
        if !status.success() {
            bail!("scp failed for {}", local.display());
        }
        Ok(())
    }

    fn ssh_checked(&self, command: &str) -> Result<()> {
        let output = self.ssh_raw(command)?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            bail!("ssh command failed: {}\n{}", command, stderr.trim());
        }
        Ok(())
    }

    fn ssh_output(&self, command: &str) -> Result<String> {
        let output = self.ssh_raw(command)?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            bail!("ssh command failed: {}\n{}", command, stderr.trim());
        }
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    fn ssh_raw(&self, command: &str) -> Result<std::process::Output> {
        Command::new("ssh")
            .arg("-p")
            .arg(self.target.port.to_string())
            .arg(self.target.destination())
            .arg(command)
            .output()
            .with_context(|| format!("ssh {}", self.target.host))
    }

    fn sudo(&self) -> &'static str {
        if self.target.user == "root" {
            ""
        } else {
            "sudo"
        }
    }
}

pub fn shell_quote(value: &str) -> String {
    if value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._:-".contains(c))
    {
        return value.to_string();
    }
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

pub fn systemd_unit() -> &'static str {
    r#"[Unit]
Description=catbox managed Xray service
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
ExecStart=/opt/catbox/xray/current/xray run -config /usr/local/etc/catbox-xray/config.json
Restart=on-failure
RestartSec=3
LimitNOFILE=1048576

[Install]
WantedBy=multi-user.target
"#
}

pub fn staging_dir(root: &Path) -> PathBuf {
    root.join("setup-staging")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ssh_target_defaults_root() {
        let target = SshTarget::parse("203.0.113.10").unwrap();
        assert_eq!(target.user, "root");
        assert_eq!(target.host, "203.0.113.10");
        assert_eq!(target.port, 22);
    }

    #[test]
    fn parse_ssh_target_user_port() {
        let target = SshTarget::parse("ubuntu@example.com:2222").unwrap();
        assert_eq!(target.user, "ubuntu");
        assert_eq!(target.host, "example.com");
        assert_eq!(target.port, 2222);
    }

    #[test]
    fn quote_shell_value() {
        assert_eq!(shell_quote("/opt/catbox/xray"), "/opt/catbox/xray");
        assert_eq!(shell_quote("a b"), "'a b'");
    }
}
