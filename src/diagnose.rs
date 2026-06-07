use crate::cli::CheckArgs;
use crate::{meow, profile::Store, remote::SshTarget};
use anyhow::Result;
use reqwest::{Client, Proxy};
use serde::Serialize;
use std::io::{self, Write};
use std::time::Duration;

#[derive(Debug, Serialize)]
pub struct DiagnoseReport {
    pub schema_version: u32,
    pub result: Status,
    pub selector: Option<String>,
    pub profile: Option<String>,
    pub server: Option<String>,
    pub endpoint: Option<String>,
    pub checks: DiagnoseChecks,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    Warning,
    Failed,
    Skipped,
}

#[derive(Debug, Serialize)]
pub struct DiagnoseChecks {
    pub profile: Check,
    pub generated_config: Check,
    pub local_runtime: Check,
    pub remote_runtime: Check,
    pub egress_ip: EgressCheck,
    pub google: HttpCheck,
}

#[derive(Debug, Serialize)]
pub struct Check {
    pub status: Status,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct EgressCheck {
    pub status: Status,
    pub direct_ip: Option<String>,
    pub routed_ip: Option<String>,
    pub ip_changed: Option<bool>,
    pub endpoint_used: Option<String>,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct HttpCheck {
    pub status: Status,
    pub url: Option<String>,
    pub http_status: Option<u16>,
    pub message: String,
}

pub async fn run(args: CheckArgs) -> Result<()> {
    let mut progress = Progress::new(true);
    let report = build_report_with_progress(args, &mut progress).await;
    print_conclusion(&report);

    if report.result == Status::Failed {
        std::process::exit(1);
    }
    Ok(())
}

pub async fn build_report(args: CheckArgs) -> DiagnoseReport {
    let mut progress = Progress::new(false);
    build_report_with_progress(args, &mut progress).await
}

async fn build_report_with_progress(args: CheckArgs, progress: &mut Progress) -> DiagnoseReport {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let timeout = Duration::from_secs(args.timeout);

    let mut report = DiagnoseReport {
        schema_version: 1,
        result: Status::Ok,
        selector: args.selector.clone(),
        profile: None,
        server: None,
        endpoint: None,
        checks: DiagnoseChecks {
            profile: Check {
                status: Status::Skipped,
                message: String::new(),
            },
            generated_config: Check {
                status: Status::Skipped,
                message: String::new(),
            },
            local_runtime: Check {
                status: Status::Skipped,
                message: String::new(),
            },
            remote_runtime: Check {
                status: Status::Skipped,
                message: String::new(),
            },
            egress_ip: EgressCheck {
                status: Status::Skipped,
                direct_ip: None,
                routed_ip: None,
                ip_changed: None,
                endpoint_used: None,
                message: String::new(),
            },
            google: HttpCheck {
                status: Status::Skipped,
                url: None,
                http_status: None,
                message: String::new(),
            },
        },
        errors,
        warnings,
    };

    progress.start("profile");
    let store = match Store::open_default() {
        Ok(store) => store,
        Err(err) => {
            report.checks.profile = failed(format!("open store: {err}"));
            progress.finish_check("Profile", &report.checks.profile);
            report.result = Status::Failed;
            report.errors.push(err.to_string());
            return report;
        }
    };

    let resolved = match store.resolve_endpoint(args.selector.as_deref()) {
        Ok(resolved) => resolved,
        Err(err) => {
            report.checks.profile = failed(err.to_string());
            progress.finish_check("Profile", &report.checks.profile);
            report.result = Status::Failed;
            report.errors.push(err.to_string());
            return report;
        }
    };

    report.profile = Some(resolved.profile.name.clone());
    report.server = Some(resolved.server.name.clone());
    report.endpoint = Some(resolved.endpoint.name.clone());
    report.checks.profile = ok("profile valid");
    progress.finish_check("Profile", &report.checks.profile);

    progress.start("generated config");
    let yaml = meow::generate_config(&resolved.profile, &resolved.endpoint);
    match store.write_generated(
        &resolved.profile,
        &resolved.server,
        &yaml,
        &crate::xray::generate_config_json(&resolved.endpoint).unwrap_or_default(),
    ) {
        Ok((path, _)) => match meow::validate_config_path(&path).await {
            Ok(()) => report.checks.generated_config = ok("embedded meow config validates"),
            Err(err) => {
                report.checks.generated_config = failed(err.to_string());
                report.errors.push(err.to_string());
            }
        },
        Err(err) => {
            report.checks.generated_config = failed(err.to_string());
            report.errors.push(err.to_string());
        }
    }
    progress.finish_check("Generated config", &report.checks.generated_config);

    progress.start("local runtime");
    let mut active_read_failed = false;
    let active = match meow::read_active(&store.runtime_dir()) {
        Ok(active) => active,
        Err(err) => {
            report.checks.local_runtime = failed(err.to_string());
            report.errors.push(err.to_string());
            active_read_failed = true;
            None
        }
    };
    if let Some(active) = &active {
        if active.profile_id != resolved.profile.id
            || active.server_id != resolved.server.id
            || active.endpoint_id != resolved.endpoint.id
        {
            let msg = "active runtime does not match selected profile";
            report.checks.local_runtime = failed(msg);
            report.errors.push(msg.to_string());
        } else {
            let url = format!("http://{}/version", active.api_addr);
            match Client::builder().timeout(timeout).build() {
                Ok(client) => match client.get(url).send().await {
                    Ok(res) if res.status().is_success() => {
                        report.checks.local_runtime = ok("meow API reachable");
                    }
                    Ok(res) => {
                        let msg = format!("meow API returned HTTP {}", res.status());
                        report.checks.local_runtime = failed(msg.clone());
                        report.errors.push(msg);
                    }
                    Err(err) => {
                        report.checks.local_runtime =
                            failed(format!("meow API unreachable: {err}"));
                        report.errors.push(err.to_string());
                    }
                },
                Err(err) => {
                    report.checks.local_runtime = failed(err.to_string());
                    report.errors.push(err.to_string());
                }
            }
        }
    } else if !active_read_failed {
        report.checks.local_runtime = failed("no active catbox runtime");
        report.errors.push("no active catbox runtime".to_string());
    }
    progress.finish_check("Local runtime", &report.checks.local_runtime);

    progress.start("remote Xray");
    let target = SshTarget {
        user: resolved.server.ssh_user.clone(),
        host: resolved.server.host.clone(),
        port: resolved.server.ssh_port,
    };
    match crate::remote::RemoteInstaller::new(target).remote_status() {
        Ok(text) => {
            let text = text.trim();
            if text == "active" {
                report.checks.remote_runtime = ok("remote catbox-xray active");
            } else if text.is_empty() {
                report.checks.remote_runtime = warning("remote status unknown or not initialized");
                report
                    .warnings
                    .push("remote status unknown or not initialized".to_string());
            } else {
                report.checks.remote_runtime = warning(format!("remote status: {text}"));
                report.warnings.push(format!("remote status: {text}"));
            }
        }
        Err(err) => {
            report.checks.remote_runtime =
                warning(format!("remote check skipped or failed: {err}"));
            report.warnings.push(format!("remote check failed: {err}"));
        }
    }
    progress.finish_check("Remote Xray", &report.checks.remote_runtime);

    progress.start("egress IP");
    let direct_client = Client::builder().timeout(timeout).build();
    let routed_client = active.as_ref().and_then(|active| {
        Client::builder()
            .timeout(timeout)
            .proxy(Proxy::all(format!("http://{}", active.mixed_addr)).ok()?)
            .build()
            .ok()
    });

    match direct_client {
        Ok(client) => {
            let direct = fetch_ip(&client).await;
            let routed = match &routed_client {
                Some(client) => fetch_ip(client).await,
                None => Err(anyhow::anyhow!("no routed client")),
            };
            match (direct, routed) {
                (Ok((direct_url, direct_ip)), Ok((routed_url, routed_ip))) => {
                    report.checks.egress_ip = EgressCheck {
                        status: if direct_ip == routed_ip {
                            Status::Warning
                        } else {
                            Status::Ok
                        },
                        direct_ip: Some(direct_ip.clone()),
                        routed_ip: Some(routed_ip.clone()),
                        ip_changed: Some(direct_ip != routed_ip),
                        endpoint_used: Some(routed_url),
                        message: if direct_ip == routed_ip {
                            "routed IP equals direct IP".to_string()
                        } else {
                            format!("direct via {direct_url}; routed IP differs")
                        },
                    };
                    if direct_ip == routed_ip {
                        report
                            .warnings
                            .push("routed IP equals direct IP".to_string());
                    }
                }
                (Ok((_direct_url, direct_ip)), Err(err)) => {
                    report.checks.egress_ip = EgressCheck {
                        status: Status::Failed,
                        direct_ip: Some(direct_ip),
                        routed_ip: None,
                        ip_changed: None,
                        endpoint_used: None,
                        message: format!("routed IP check failed: {err}"),
                    };
                    report.errors.push(err.to_string());
                }
                (Err(err), _) => {
                    report.checks.egress_ip = EgressCheck {
                        status: Status::Warning,
                        direct_ip: None,
                        routed_ip: None,
                        ip_changed: None,
                        endpoint_used: None,
                        message: format!("direct IP check failed: {err}"),
                    };
                    report.warnings.push(err.to_string());
                }
            }
        }
        Err(err) => {
            report.checks.egress_ip.status = Status::Warning;
            report.checks.egress_ip.message = err.to_string();
            report.warnings.push(err.to_string());
        }
    }
    progress.finish_egress(&report.checks.egress_ip);

    progress.start("Google connectivity");
    if let Some(client) = &routed_client {
        match check_google(client).await {
            Ok((url, status)) => {
                report.checks.google = HttpCheck {
                    status: Status::Ok,
                    url: Some(url),
                    http_status: Some(status),
                    message: "google reachable".to_string(),
                };
            }
            Err(err) => {
                report.checks.google = HttpCheck {
                    status: Status::Failed,
                    url: None,
                    http_status: None,
                    message: err.to_string(),
                };
                report.errors.push(err.to_string());
            }
        }
    } else {
        report.checks.google = HttpCheck {
            status: Status::Failed,
            url: None,
            http_status: None,
            message: "no routed client".to_string(),
        };
        report.errors.push("no routed client".to_string());
    }
    progress.finish_http("Google", &report.checks.google);

    errors = report.errors.clone();
    warnings = report.warnings.clone();
    report.result = aggregate(&report.checks, &errors, &warnings);
    report
}

async fn fetch_ip(client: &Client) -> Result<(String, String)> {
    for url in [
        "https://api.ipify.org?format=json",
        "https://api64.ipify.org?format=json",
        "https://ifconfig.co/json",
    ] {
        let response = client.get(url).send().await;
        let Ok(response) = response else {
            continue;
        };
        if !response.status().is_success() {
            continue;
        }
        let value: serde_json::Value = response.json().await?;
        if let Some(ip) = value.get("ip").and_then(|v| v.as_str()) {
            return Ok((url.to_string(), ip.to_string()));
        }
    }
    anyhow::bail!("all IP check endpoints failed")
}

async fn check_google(client: &Client) -> Result<(String, u16)> {
    for url in [
        "https://www.google.com/generate_204",
        "https://www.gstatic.com/generate_204",
        "https://www.google.com/",
    ] {
        let response = client.get(url).send().await;
        let Ok(response) = response else {
            continue;
        };
        let status = response.status();
        if status.as_u16() == 204 || status.is_success() || status.is_redirection() {
            return Ok((url.to_string(), status.as_u16()));
        }
    }
    anyhow::bail!("google connectivity failed")
}

fn aggregate(checks: &DiagnoseChecks, errors: &[String], warnings: &[String]) -> Status {
    if !errors.is_empty()
        || checks.profile.status == Status::Failed
        || checks.generated_config.status == Status::Failed
        || checks.local_runtime.status == Status::Failed
        || checks.egress_ip.status == Status::Failed
        || checks.google.status == Status::Failed
    {
        return Status::Failed;
    }
    if !warnings.is_empty()
        || checks.remote_runtime.status == Status::Warning
        || checks.egress_ip.status == Status::Warning
    {
        return Status::Warning;
    }
    Status::Ok
}

fn ok(message: impl Into<String>) -> Check {
    Check {
        status: Status::Ok,
        message: message.into(),
    }
}

fn warning(message: impl Into<String>) -> Check {
    Check {
        status: Status::Warning,
        message: message.into(),
    }
}

fn failed(message: impl Into<String>) -> Check {
    Check {
        status: Status::Failed,
        message: message.into(),
    }
}

fn print_conclusion(report: &DiagnoseReport) {
    match report.result {
        Status::Ok => println!("Conclusion: ✅ OK - route is usable."),
        Status::Warning => println!("Conclusion: ⚠️ WARNING - route completed with warnings."),
        Status::Failed => println!("Conclusion: ❌ FAILED - route is not usable."),
        Status::Skipped => println!("Conclusion: skipped."),
    }
}

struct Progress {
    enabled: bool,
}

impl Progress {
    fn new(enabled: bool) -> Self {
        Self { enabled }
    }

    fn start(&mut self, label: &str) {
        if !self.enabled {
            return;
        }
        println!("Checking {label}...");
        flush_stdout();
    }

    fn finish_check(&mut self, label: &str, check: &Check) {
        self.finish(label, check.status, &check.message);
    }

    fn finish_egress(&mut self, check: &EgressCheck) {
        let mut message = check.message.clone();
        if let Some(ip) = &check.routed_ip {
            message = format!("{message}; routed_ip={ip}");
        }
        self.finish("Egress IP", check.status, &message);
    }

    fn finish_http(&mut self, label: &str, check: &HttpCheck) {
        let mut message = check.message.clone();
        if let Some(status) = check.http_status {
            message = format!("{message}; http_status={status}");
        }
        self.finish(label, check.status, &message);
    }

    fn finish(&mut self, label: &str, status: Status, message: &str) {
        if !self.enabled {
            return;
        }
        println!("{} {label}: {message}", status_marker(status));
        flush_stdout();
    }
}

fn status_marker(status: Status) -> &'static str {
    match status {
        Status::Ok => "✅",
        Status::Warning => "⚠️",
        Status::Failed => "❌",
        Status::Skipped => "⏭",
    }
}

fn flush_stdout() {
    let _ = io::stdout().flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregate_failed_when_error() {
        let checks = DiagnoseChecks {
            profile: ok(""),
            generated_config: ok(""),
            local_runtime: ok(""),
            remote_runtime: ok(""),
            egress_ip: EgressCheck {
                status: Status::Ok,
                direct_ip: None,
                routed_ip: None,
                ip_changed: None,
                endpoint_used: None,
                message: String::new(),
            },
            google: HttpCheck {
                status: Status::Ok,
                url: None,
                http_status: None,
                message: String::new(),
            },
        };
        assert_eq!(
            aggregate(&checks, &[String::from("x")], &[]),
            Status::Failed
        );
    }
}
