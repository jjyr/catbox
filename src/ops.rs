use crate::cli::{SelectorArgs, SetupArgs};
use crate::daemon::{self, DaemonRequest};
use crate::meow;
use crate::profile::{Profile, Store, XrayReleaseState, generated_alias, now_rfc3339};
use crate::remote::{RemoteInstaller, SshTarget, staging_dir};
use crate::xray;
use anyhow::{Context, Result, bail};

pub async fn setup(args: SetupArgs) -> Result<()> {
    let store = Store::open_default()?;
    let target = SshTarget::parse(&args.target)?;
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

    let installer = RemoteInstaller::new(target);
    let arch = if args.dry_run {
        std::env::consts::ARCH.to_string()
    } else {
        installer
            .probe_arch()
            .context("detect remote architecture")?
    };

    let release = xray::resolve_release(args.xray_tag.as_deref(), &arch)
        .await
        .context("resolve Xray release")?;
    let asset = xray::download_verified(release, &store.cache_dir())
        .await
        .context("download and verify Xray release asset")?;

    profile.servers[0].remote.xray_release = Some(XrayReleaseState {
        tag: asset.release.tag.clone(),
        asset: asset.release.asset_name.clone(),
        asset_digest: format!("sha256:{}", asset.release.sha256),
        download_url: asset.release.download_url.clone(),
        installed_at: now_rfc3339()?,
    });

    let meow_yaml = meow::generate_config(&profile, &endpoint);
    let (_meow_path, _xray_path) = store.write_generated(
        &profile,
        &profile.servers[0],
        &meow_yaml,
        &bundle.config_json,
    )?;
    let profile_path = store.save_profile(&mut profile)?;

    if args.dry_run {
        println!(
            "created profile {} at {}",
            profile.name,
            profile_path.display()
        );
        println!("dry-run: remote install skipped");
        return Ok(());
    }

    let staging = staging_dir(store.runtime_dir().as_path());
    std::fs::create_dir_all(&staging)?;
    installer.install(&profile, &profile.servers[0], &asset, &bundle, &staging)?;

    println!("setup complete: {}", profile.name);
    println!("profile: {}", profile_path.display());
    Ok(())
}

pub async fn connect(args: SelectorArgs) -> Result<()> {
    let store = Store::open_default()?;
    daemon::ensure_running(&store).await?;
    let response = daemon::request(
        &store,
        DaemonRequest::Connect {
            selector: args.selector,
        },
    )
    .await?;
    if !response.ok {
        bail!("{}", response.message);
    }
    let active = response
        .status
        .active
        .as_ref()
        .context("daemon reported connected without active runtime")?;
    println!(
        "connected: pid={} mixed={}",
        active.owner_pid, active.mixed_addr
    );
    Ok(())
}

pub async fn disconnect(args: SelectorArgs) -> Result<()> {
    let store = Store::open_default()?;
    let response = match daemon::request(
        &store,
        DaemonRequest::Disconnect {
            selector: args.selector,
        },
    )
    .await
    {
        Ok(response) => response,
        Err(_) => {
            if let Some(active) = meow::read_active(&store.runtime_dir())? {
                println!(
                    "disconnected: runtime is owned by {:?} pid {}; stop it from that owner",
                    active.owner, active.owner_pid
                );
            } else {
                println!("disconnected: no active catbox daemon");
            }
            return Ok(());
        }
    };
    if !response.ok {
        bail!("{}", response.message);
    }
    println!("{}", response.message);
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
