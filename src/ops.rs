use crate::cli::{CheckArgs, ExportArgs, SelectorArgs, SetupArgs, UninstallArgs};
use crate::meow::{self, RuntimeOwner};
use crate::profile::{
    Profile, ResolvedEndpoint, Store, XrayReleaseState, generated_alias, now_rfc3339, write_private,
};
use crate::remote::{RemoteInstaller, SshTarget, staging_dir};
use crate::{diagnose, ui, xray};
use anyhow::{Context, Result, bail};
use std::io::{self, IsTerminal, Write};
use std::time::{Duration, Instant};
use tokio::net::TcpStream;

pub async fn setup(args: SetupArgs) -> Result<()> {
    let store = Store::open_default()?;
    let target = SshTarget::parse(&args.target)?;
    let installer = RemoteInstaller::new(target.clone());

    println!("setting up catbox on {}...", target.destination());

    if !args.dry_run {
        step_start("checking remote deployment");
        let deployment = installer
            .deployment_status()
            .context("check remote catbox deployment")?;
        if deployment.usable() {
            step_done(format!(
                "catbox-xray is already installed and running ({})",
                deployment.summary()
            ));
            println!("setup skipped: remote is already usable");
            print_matching_local_profiles(&store, &target.host)?;
            println!("to redeploy cleanly, run: catbox uninstall {}", args.target);
            return Ok(());
        }
        if deployment.exists() {
            step_failed("incomplete catbox deployment found");
            bail!(
                "remote has partial catbox state ({}). Run `catbox uninstall {}` before setup.",
                deployment.summary(),
                args.target
            );
        }
        step_done("no existing catbox deployment found");
    }

    step_start("preparing local profile");
    let name = args.name.unwrap_or_else(generated_alias);
    let mut profile = Profile::new(
        name.clone(),
        target.host.clone(),
        target.user.clone(),
        target.port,
        args.vless_port,
        args.mixed_port,
        args.api_port,
    )?;
    let server = profile.servers[0].clone();
    let endpoint = server.endpoints[0].clone();
    let bundle = xray::generate_bundle(&profile, &server, &endpoint)?;
    step_done(format!("profile prepared: {}", profile.name));

    let release = if args.dry_run {
        println!("dry-run: remote Xray release resolution skipped");
        None
    } else {
        step_start("checking remote system");
        let arch = installer
            .probe_arch()
            .context("detect remote architecture")?;
        step_done(format!("architecture detected: {arch}"));

        step_start("resolving Xray release on remote");
        let release = installer
            .resolve_xray_release(args.xray_tag.as_deref(), &arch)
            .context("resolve Xray release from remote host")?;
        step_done(format!("selected Xray release: {}", release.tag));
        Some(release)
    };

    if let Some(release) = &release {
        profile.servers[0].remote.xray_release = Some(XrayReleaseState {
            tag: release.tag.clone(),
            asset: release.asset_name.clone(),
            asset_digest: format!("sha256:{}", release.sha256),
            download_url: release.download_url.clone(),
            installed_at: now_rfc3339()?,
        });
    }

    step_start("writing local generated configs");
    let meow_yaml = meow::generate_config(&profile, &endpoint);
    let (_meow_path, _xray_path) = store.write_generated(
        &profile,
        &profile.servers[0],
        &meow_yaml,
        &bundle.config_json,
    )?;
    step_done("generated client and server configs");

    if args.dry_run {
        step_start("saving local profile");
        let profile_path = store.save_profile(&mut profile)?;
        step_done(format!("profile saved: {}", profile_path.display()));
        println!("dry-run: remote install skipped");
        return Ok(());
    }

    let release = release.context("resolved Xray release missing for non-dry-run setup")?;

    step_start("downloading and verifying Xray release on remote");
    installer
        .install_xray_release(&release)
        .context("download, verify, and install Xray release on remote host")?;
    step_done(format!(
        "remote verified {} with .dgst SHA2-256",
        release.asset_name
    ));

    step_start("installing remote Xray service");
    let staging = staging_dir(store.runtime_dir().as_path());
    std::fs::create_dir_all(&staging)?;
    installer.install(&profile, &profile.servers[0], &release, &bundle, &staging)?;
    profile.servers[0].status.ssh = "reachable".to_string();
    profile.servers[0].status.install = "installed".to_string();
    profile.servers[0].status.service = "running".to_string();
    profile.servers[0].status.last_checked_at = now_rfc3339()?;
    profile.servers[0].status.ping_ms =
        tcp_ping_ms(&profile.servers[0].host, endpoint.vless.port).await;
    step_done("catbox-xray installed and started");

    step_start("saving local profile");
    let profile_path = store.save_profile(&mut profile)?;
    step_done(format!("profile saved: {}", profile_path.display()));

    println!("setup complete: {}", profile.name);
    println!("next: catbox check {}", profile.name);
    Ok(())
}

pub async fn list() -> Result<()> {
    let store = Store::open_default()?;
    if io::stdout().is_terminal() {
        return ui::list_profiles(&store).await;
    }

    let profiles = store.load_profiles()?;
    if profiles.is_empty() {
        println!("no profiles found under {}", store.profiles_dir().display());
        return Ok(());
    }

    println!("checking saved profiles...");
    let mut rows = Vec::new();
    for (mut profile, _path) in profiles {
        for idx in 0..profile.servers.len() {
            let endpoint = profile.servers[idx].endpoints.first().cloned();
            let ping_ms = match endpoint {
                Some(endpoint) => {
                    tcp_ping_ms(&profile.servers[idx].host, endpoint.vless.port).await
                }
                None => None,
            };

            let target = SshTarget {
                user: profile.servers[idx].ssh_user.clone(),
                host: profile.servers[idx].host.clone(),
                port: profile.servers[idx].ssh_port,
            };
            match RemoteInstaller::new(target).deployment_status() {
                Ok(deployment)
                    if deployment.usable()
                        && deployment.matches_profile(&profile, &profile.servers[idx]) =>
                {
                    profile.servers[idx].status.install = "installed".to_string();
                    profile.servers[idx].status.service = "running".to_string();
                }
                Ok(deployment)
                    if deployment.exists()
                        && deployment.matches_profile(&profile, &profile.servers[idx]) =>
                {
                    profile.servers[idx].status.install = "installed".to_string();
                    profile.servers[idx].status.service = if deployment.service_active {
                        "running".to_string()
                    } else {
                        "stopped".to_string()
                    };
                }
                Ok(deployment) if deployment.exists() => {
                    profile.servers[idx].status.install = "not-initialized".to_string();
                    profile.servers[idx].status.service = "mismatch".to_string();
                }
                Ok(_) => {
                    profile.servers[idx].status.install = "not-initialized".to_string();
                    profile.servers[idx].status.service = "stopped".to_string();
                }
                Err(_) => {
                    profile.servers[idx].status.install = "unknown".to_string();
                    profile.servers[idx].status.service = "unknown".to_string();
                }
            }
            profile.servers[idx].status.ping_ms = ping_ms;
            profile.servers[idx].status.last_checked_at = now_rfc3339()?;

            rows.push(ListRow {
                name: profile.name.clone(),
                id: short_id(&profile.id),
                host: profile.servers[idx].host.clone(),
                remote: profile.servers[idx].status.install.clone(),
                service: profile.servers[idx].status.service.clone(),
                ping_ms,
            });
        }
        let _ = store.save_profile(&mut profile);
    }

    rows.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.host.cmp(&b.host)));
    println!();
    println!(
        "{:<24} {:<8} {:<18} {:<16} {:<10} {:<8}",
        "NAME", "ID", "HOST", "REMOTE", "SERVICE", "PING"
    );
    for row in &rows {
        println!(
            "{:<24} {:<8} {:<18} {:<16} {:<10} {:<8}",
            row.name,
            row.id,
            row.host,
            row.remote,
            row.service,
            format_ping(row.ping_ms)
        );
    }
    println!();
    println!("{} profiles", rows.len());
    Ok(())
}

pub async fn start(args: SelectorArgs) -> Result<()> {
    let store = Store::open_default()?;
    let resolved = resolve_or_select(&store, args.selector, "Start")?;

    println!("starting {}...", resolved.profile.name);
    step_start("loading profile");
    step_done(format!(
        "{} on {}",
        resolved.profile.name, resolved.server.host
    ));

    step_start("generating meow config");
    let yaml = meow::generate_config(&resolved.profile, &resolved.endpoint);
    let (meow_path, _) = store.write_generated(
        &resolved.profile,
        &resolved.server,
        &yaml,
        &xray::generate_config_json(&resolved.endpoint)?,
    )?;
    meow::validate_config_path(&meow_path).await?;
    step_done(format!("config ready: {}", meow_path.display()));

    step_start("starting embedded meow runtime");
    let runtime = meow::start_runtime(
        &meow_path,
        &store,
        &resolved.profile,
        &resolved.server.id,
        &resolved.endpoint,
        RuntimeOwner::Cli,
    )
    .await?;
    if let Err(err) = meow::wait_until_ready(runtime.active(), Duration::from_secs(5)).await {
        let _ = runtime.stop(&store).await;
        return Err(err);
    }
    let active = runtime.active().clone();
    step_done("runtime ready");

    println!("started: {}", resolved.profile.name);
    println!("local proxy: {}", active.mixed_addr);
    println!("web ui: http://{}/ui", active.api_addr);
    println!("press Ctrl-C to stop");

    tokio::signal::ctrl_c().await?;
    let stopped = runtime.stop(&store).await?;
    println!("stopped: pid={}", stopped.owner_pid);
    Ok(())
}

pub async fn check(mut args: CheckArgs) -> Result<()> {
    let store = Store::open_default()?;
    if args.selector.is_none() {
        let resolved = ui::select_endpoint(&store, "Check")?;
        args.selector = Some(resolved.endpoint.id);
    }
    diagnose::run(args).await
}

pub async fn export(args: ExportArgs) -> Result<()> {
    let store = Store::open_default()?;
    let resolved = resolve_or_select(&store, args.selector, "Export")?;
    let yaml = meow::generate_config(&resolved.profile, &resolved.endpoint);

    if args.stdout {
        print!("{yaml}");
        return Ok(());
    }

    println!("exporting {}...", resolved.profile.name);
    step_start("validating client config");
    let (meow_path, _) = store.write_generated(
        &resolved.profile,
        &resolved.server,
        &yaml,
        &xray::generate_config_json(&resolved.endpoint)?,
    )?;
    meow::validate_config_path(&meow_path).await?;
    step_done("client config is valid");

    step_start("writing export file");
    let file_name = format!("{}-client.yaml", sanitize_file_stem(&resolved.profile.name));
    let export_path = store.exports_dir().join(file_name);
    write_private(&export_path, yaml.as_bytes())?;
    step_done(format!("export written: {}", export_path.display()));

    println!("export complete: {}", export_path.display());
    Ok(())
}

pub async fn uninstall(args: UninstallArgs) -> Result<()> {
    let store = Store::open_default()?;
    let (target, profile_path, display_name) = match args.target {
        Some(target) => match store.resolve_endpoint(Some(&target)) {
            Ok(resolved) => (
                SshTarget {
                    user: resolved.server.ssh_user,
                    host: resolved.server.host,
                    port: resolved.server.ssh_port,
                },
                Some(resolved.profile_path),
                resolved.profile.name,
            ),
            Err(_) => {
                let target = SshTarget::parse(&target)?;
                let display_name = target.destination();
                (target, None, display_name)
            }
        },
        None => {
            let resolved = ui::select_endpoint(&store, "Uninstall")?;
            (
                SshTarget {
                    user: resolved.server.ssh_user,
                    host: resolved.server.host,
                    port: resolved.server.ssh_port,
                },
                Some(resolved.profile_path),
                resolved.profile.name,
            )
        }
    };

    println!("uninstalling {display_name}...");
    let installer = RemoteInstaller::new(target);
    step_start("checking remote deployment");
    let deployment = installer
        .deployment_status()
        .context("check remote catbox deployment")?;
    if !deployment.exists() {
        step_done("no catbox deployment found on remote");
        println!("uninstall skipped");
        return Ok(());
    }
    step_done(format!(
        "found catbox deployment ({})",
        deployment.summary()
    ));

    step_start("removing remote catbox deployment");
    installer
        .uninstall()
        .context("uninstall remote catbox deployment")?;
    step_done("remote catbox deployment removed");
    if let Some(path) = profile_path {
        println!("local profile preserved: {}", path.display());
    }
    Ok(())
}

pub async fn ensure_can_generate() -> Result<()> {
    let store = Store::open_default()?;
    let resolved = store.resolve_endpoint(None)?;
    let yaml = meow::generate_config(&resolved.profile, &resolved.endpoint);
    let (meow_path, _) = store.write_generated(
        &resolved.profile,
        &resolved.server,
        &yaml,
        &xray::generate_config_json(&resolved.endpoint)?,
    )?;
    meow::validate_config_path(&meow_path).await?;
    Ok(())
}

fn resolve_or_select(
    store: &Store,
    selector: Option<String>,
    title: &str,
) -> Result<ResolvedEndpoint> {
    match selector {
        Some(selector) => store.resolve_endpoint(Some(&selector)),
        None => ui::select_endpoint(store, title),
    }
}

fn print_matching_local_profiles(store: &Store, host: &str) -> Result<()> {
    let matches = store
        .load_profiles()?
        .into_iter()
        .filter(|(profile, _)| profile.servers.iter().any(|server| server.host == host))
        .collect::<Vec<_>>();

    if matches.is_empty() {
        println!(
            "warning: no local profile matched this host; setup cannot reconstruct remote secrets"
        );
        return Ok(());
    }

    for (profile, path) in matches {
        println!("local profile: {} ({})", profile.name, path.display());
    }
    Ok(())
}

async fn tcp_ping_ms(host: &str, port: u16) -> Option<u64> {
    let addr = format!("{host}:{port}");
    let start = Instant::now();
    let result = tokio::time::timeout(Duration::from_secs(2), TcpStream::connect(addr)).await;
    match result {
        Ok(Ok(_)) => Some(start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64),
        _ => None,
    }
}

fn format_ping(ping: Option<u64>) -> String {
    ping.map(|value| format!("{value}ms"))
        .unwrap_or_else(|| "-".to_string())
}

fn sanitize_file_stem(value: &str) -> String {
    let stem = value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    if stem.is_empty() {
        "catbox".to_string()
    } else {
        stem
    }
}

fn short_id(value: &str) -> String {
    value.chars().take(8).collect()
}

fn step_start(message: &str) {
    println!("{message}...");
    flush_stdout();
}

fn step_done(message: impl AsRef<str>) {
    println!("✓ {}", message.as_ref());
    flush_stdout();
}

fn step_failed(message: &str) {
    println!("❌ {message}");
    flush_stdout();
}

fn flush_stdout() {
    let _ = io::stdout().flush();
}

#[derive(Debug)]
struct ListRow {
    name: String,
    id: String,
    host: String,
    remote: String,
    service: String,
    ping_ms: Option<u64>,
}
