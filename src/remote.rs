use crate::profile::{Profile, Server};
use crate::xray::{self, SelectedRelease, XrayConfigBundle};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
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

#[derive(Debug, Clone)]
pub struct RemoteDeploymentStatus {
    pub marker: bool,
    pub xray_binary: bool,
    pub service_active: bool,
    pub any_catbox_path: bool,
    pub marker_profile_id: Option<String>,
    pub marker_server_id: Option<String>,
}

impl RemoteDeploymentStatus {
    pub fn usable(&self) -> bool {
        self.marker && self.xray_binary && self.service_active
    }

    pub fn exists(&self) -> bool {
        self.marker || self.xray_binary || self.service_active || self.any_catbox_path
    }

    pub fn matches_profile(&self, profile: &Profile, server: &Server) -> bool {
        self.marker_profile_id.as_deref() == Some(profile.id.as_str())
            && self.marker_server_id.as_deref() == Some(server.id.as_str())
    }

    pub fn summary(&self) -> String {
        format!(
            "marker={} xray_binary={} service_active={} catbox_paths={}",
            self.marker, self.xray_binary, self.service_active, self.any_catbox_path
        )
    }
}

impl RemoteInstaller {
    pub fn new(target: SshTarget) -> Self {
        Self { target }
    }

    pub fn probe_arch(&self) -> Result<String> {
        let output = self.ssh_output("uname -m")?;
        Ok(output.trim().to_string())
    }

    pub fn resolve_xray_release(&self, tag: Option<&str>, arch: &str) -> Result<SelectedRelease> {
        let metadata = self.remote_download_text(&xray::release_metadata_url(tag))?;
        let asset = xray::select_release_asset(&metadata, tag, arch)?;
        let dgst = self.remote_download_text(&asset.digest_url)?;
        let sha256 = xray::parse_sha2_256(&dgst)?;
        Ok(asset.with_sha256(sha256))
    }

    pub fn deployment_status(&self) -> Result<RemoteDeploymentStatus> {
        self.deployment_status_with_ssh_options(&[])
    }

    pub fn deployment_status_quick(&self) -> Result<RemoteDeploymentStatus> {
        self.deployment_status_with_ssh_options(&["-o", "BatchMode=yes", "-o", "ConnectTimeout=5"])
    }

    fn deployment_status_with_ssh_options(
        &self,
        ssh_options: &[&str],
    ) -> Result<RemoteDeploymentStatus> {
        let marker =
            self.remote_test_with_options("test -f /opt/catbox/state/server.json", ssh_options)?;
        let marker_json = if marker {
            Some(self.ssh_output_with_options("cat /opt/catbox/state/server.json", ssh_options)?)
        } else {
            None
        };
        let marker_value = marker_json
            .as_deref()
            .and_then(|text| serde_json::from_str::<Value>(text).ok());
        let marker_profile_id = marker_value
            .as_ref()
            .and_then(|value| value.get("profile_id"))
            .and_then(|value| value.as_str())
            .map(ToString::to_string);
        let marker_server_id = marker_value
            .as_ref()
            .and_then(|value| value.get("server_id"))
            .and_then(|value| value.as_str())
            .map(ToString::to_string);
        Ok(RemoteDeploymentStatus {
            marker,
            xray_binary: self.remote_test_with_options(
                "test -x /opt/catbox/xray/current/xray",
                ssh_options,
            )?,
            service_active: self.remote_test_with_options(
                "systemctl is-active --quiet catbox-xray",
                ssh_options,
            )?,
            any_catbox_path: self.remote_test_with_options(
                "test -e /opt/catbox/xray -o -e /opt/catbox/state -o -e /usr/local/etc/catbox-xray -o -e /etc/systemd/system/catbox-xray.service",
                ssh_options,
            )?,
            marker_profile_id,
            marker_server_id,
        })
    }

    pub fn install_xray_release(&self, release: &SelectedRelease) -> Result<()> {
        let release_dir = format!("/opt/catbox/xray/releases/{}", release.tag);
        let script = format!(
            r#"set -eu
sudo_cmd={}
tag={}
asset_name={}
download_url={}
digest_url={}
expected_sha={}
release_dir={}
work_dir="/tmp/catbox-xray-${{tag}}"
trap 'rm -rf "$work_dir"' EXIT

fetch_to_file() {{
    url="$1"
    output="$2"
    if command -v curl >/dev/null 2>&1; then
        curl -fL --retry 3 -H 'User-Agent: catbox' -o "$output" "$url"
    elif command -v wget >/dev/null 2>&1; then
        wget -O "$output" --header='User-Agent: catbox' "$url"
    else
        echo "remote host needs curl or wget to download Xray" >&2
        exit 127
    fi
}}

hash_file() {{
    path="$1"
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$path" | awk '{{print tolower($1)}}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$path" | awk '{{print tolower($1)}}'
    else
        echo "remote host needs sha256sum or shasum to verify Xray" >&2
        exit 127
    fi
}}

extract_zip() {{
    archive="$1"
    output="$2"
    if command -v unzip >/dev/null 2>&1; then
        unzip -q "$archive" -d "$output"
    elif command -v python3 >/dev/null 2>&1; then
        python3 - "$archive" "$output" <<'PY'
import os
import pathlib
import sys
import zipfile

archive = sys.argv[1]
output = pathlib.Path(sys.argv[2]).resolve()
prefix = str(output) + os.sep

with zipfile.ZipFile(archive) as zf:
    for member in zf.infolist():
        target = (output / member.filename).resolve()
        if str(target) != str(output) and not str(target).startswith(prefix):
            raise RuntimeError("unsafe zip path: " + member.filename)
        zf.extract(member, output)
PY
    else
        echo "remote host needs unzip or python3 to install Xray" >&2
        exit 127
    fi
}}

rm -rf "$work_dir"
mkdir -p "$work_dir/extracted"
fetch_to_file "$download_url" "$work_dir/$asset_name"
fetch_to_file "$digest_url" "$work_dir/$asset_name.dgst"
digest_sha="$(awk -F= '/^SHA2-256[[:space:]]*=/ {{gsub(/[[:space:]]/, "", $2); print tolower($2); exit}}' "$work_dir/$asset_name.dgst")"
if [ -z "$digest_sha" ]; then
    echo "Xray digest sidecar missing SHA2-256" >&2
    exit 1
fi
if [ "$digest_sha" != "$expected_sha" ]; then
    echo "Xray digest sidecar changed: expected $expected_sha got $digest_sha" >&2
    exit 1
fi
actual_sha="$(hash_file "$work_dir/$asset_name")"
if [ "$actual_sha" != "$digest_sha" ]; then
    echo "Xray asset digest mismatch: expected $digest_sha got $actual_sha" >&2
    exit 1
fi
extract_zip "$work_dir/$asset_name" "$work_dir/extracted"
test -f "$work_dir/extracted/xray" || {{
    echo "Xray asset did not contain xray binary" >&2
    exit 1
}}
chmod 0755 "$work_dir/extracted/xray"
$sudo_cmd mkdir -p "$release_dir"
$sudo_cmd install -D -m 0755 "$work_dir/extracted/xray" "$release_dir/xray"
"$release_dir/xray" version >/dev/null
if [ -f "$work_dir/extracted/geoip.dat" ]; then
    $sudo_cmd install -D -m 0644 "$work_dir/extracted/geoip.dat" "$release_dir/geoip.dat"
fi
if [ -f "$work_dir/extracted/geosite.dat" ]; then
    $sudo_cmd install -D -m 0644 "$work_dir/extracted/geosite.dat" "$release_dir/geosite.dat"
fi
rm -rf "$work_dir"
"#,
            shell_quote(self.sudo()),
            shell_quote(&release.tag),
            shell_quote(&release.asset_name),
            shell_quote(&release.download_url),
            shell_quote(&release.digest_url),
            shell_quote(&release.sha256),
            shell_quote(&release_dir),
        );
        self.ssh_checked(&format!("sh -c {}", shell_quote(&script)))
    }

    pub fn install(
        &self,
        profile: &Profile,
        server: &Server,
        release: &SelectedRelease,
        bundle: &XrayConfigBundle,
        staging_dir: &Path,
    ) -> Result<()> {
        let release_dir = format!("/opt/catbox/xray/releases/{}", release.tag);
        self.ssh_checked(&format!(
            "{} mkdir -p {} /opt/catbox/state /usr/local/etc/catbox-xray/certs",
            self.sudo(),
            shell_quote(&release_dir)
        ))?;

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
            "current_release": release.tag,
            "asset_sha2_256": release.sha256,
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

    pub fn uninstall(&self) -> Result<()> {
        let script = r#"
set -eu
systemctl stop catbox-xray >/dev/null 2>&1 || true
systemctl disable catbox-xray >/dev/null 2>&1 || true
rm -f /etc/systemd/system/catbox-xray.service
systemctl daemon-reload >/dev/null 2>&1 || true
rm -rf /opt/catbox/xray /opt/catbox/state /usr/local/etc/catbox-xray
"#;
        self.ssh_checked(&format!("{} sh -c {}", self.sudo(), shell_quote(script)))
    }

    pub fn remote_status(&self) -> Result<String> {
        self.ssh_output(
            "test -f /opt/catbox/state/server.json && systemctl is-active catbox-xray || true",
        )
    }

    fn remote_test_with_options(&self, command: &str, ssh_options: &[&str]) -> Result<bool> {
        Ok(self
            .ssh_raw_with_options(command, ssh_options)?
            .status
            .success())
    }

    fn remote_download_text(&self, url: &str) -> Result<String> {
        let script = format!(
            r#"set -eu
url={}
if command -v curl >/dev/null 2>&1; then
    curl -fsSL -H 'Accept: application/vnd.github+json' -H 'User-Agent: catbox' "$url"
elif command -v wget >/dev/null 2>&1; then
    wget -qO- --header='Accept: application/vnd.github+json' --header='User-Agent: catbox' "$url"
else
    echo "remote host needs curl or wget to fetch Xray release metadata" >&2
    exit 127
fi
"#,
            shell_quote(url)
        );
        self.ssh_output(&format!("sh -c {}", shell_quote(&script)))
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
        self.ssh_output_with_options(command, &[])
    }

    fn ssh_output_with_options(&self, command: &str, ssh_options: &[&str]) -> Result<String> {
        let output = self.ssh_raw_with_options(command, ssh_options)?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            bail!("ssh command failed: {}\n{}", command, stderr.trim());
        }
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    fn ssh_raw(&self, command: &str) -> Result<std::process::Output> {
        self.ssh_raw_with_options(command, &[])
    }

    fn ssh_raw_with_options(
        &self,
        command: &str,
        ssh_options: &[&str],
    ) -> Result<std::process::Output> {
        let mut process = Command::new("ssh");
        process.args(ssh_options);
        process
            .arg("-p")
            .arg(self.target.port.to_string())
            .arg(self.target.destination())
            .arg(command);
        process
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

    #[test]
    fn deployment_status_marks_complete_install_usable() {
        let status = RemoteDeploymentStatus {
            marker: true,
            xray_binary: true,
            service_active: true,
            any_catbox_path: true,
            marker_profile_id: None,
            marker_server_id: None,
        };

        assert!(status.usable());
        assert!(status.exists());
    }

    #[test]
    fn deployment_status_marks_partial_install_existing_but_not_usable() {
        let status = RemoteDeploymentStatus {
            marker: false,
            xray_binary: false,
            service_active: false,
            any_catbox_path: true,
            marker_profile_id: None,
            marker_server_id: None,
        };

        assert!(!status.usable());
        assert!(status.exists());
    }
}
