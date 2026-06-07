# meow-rs Embedded Runtime Integration Spec

## Goal

Replace catbox's local `meow` child-process runtime with an embedded `meow-rs` runtime.

The reference implementation is:

```text
/Users/jjy/Workspace/meow/core/src/main/rust/mihomo-android-ffi
```

That project uses JNI/FFI because Android/Kotlin calls into Rust. catbox does not need FFI, JNI, TUN, or Android socket protection, but it can reuse the same core pattern: depend on `meow-rs` crates directly, load config in-process, build a `Tunnel`, start API/listener tasks, and keep a runtime handle for shutdown/status.

## Source Findings

### Dependency shape

`mihomo-android-ffi/Cargo.toml` depends on `meow-rs` crates directly from GitHub tag `v0.12.0`:

- `meow-config`
- `meow-tunnel`
- `meow-dns`
- `meow-api`
- `meow-common`
- `meow-transport`
- `meow-proxy`

It also enables protocol/transport features on the dependent crates, such as:

- `anytls`
- `ech-tls-tunnel`
- `tls`
- `ws`
- `grpc`
- `h2`
- `httpupgrade`

catbox should use local path dependencies during development:

```toml
meow-config = { path = "/Users/jjy/Workspace/meow-rs/crates/meow-config" }
meow-tunnel = { path = "/Users/jjy/Workspace/meow-rs/crates/meow-tunnel" }
meow-dns = { path = "/Users/jjy/Workspace/meow-rs/crates/meow-dns" }
meow-api = { path = "/Users/jjy/Workspace/meow-rs/crates/meow-api" }
meow-common = { path = "/Users/jjy/Workspace/meow-rs/crates/meow-common" }
meow-transport = { path = "/Users/jjy/Workspace/meow-rs/crates/meow-transport" }
meow-proxy = { path = "/Users/jjy/Workspace/meow-rs/crates/meow-proxy" }
```

If catbox later needs reproducible external builds, switch those to a pinned Git tag or commit.

### Runtime state

The Android FFI crate uses process-global state:

- a singleton Tokio runtime,
- a mutex-protected optional engine state,
- a `Tunnel` handle stored inside the engine state,
- task handles for API/background tasks,
- a shared log broadcast channel.

Relevant pattern:

```rust
static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
static ENGINE: Mutex<Option<EngineState>> = Mutex::new(None);

pub(crate) struct EngineState {
    pub(crate) tunnel: Tunnel,
    _handles: Vec<tokio::task::JoinHandle<()>>,
}
```

catbox should not use JNI globals, but it should keep the same lifecycle idea in a normal Rust service object:

```rust
pub struct EmbeddedMeowRuntime {
    tunnel: meow_tunnel::Tunnel,
    handles: Vec<tokio::task::JoinHandle<()>>,
    api_addr: Option<std::net::SocketAddr>,
    mixed_addr: Option<std::net::SocketAddr>,
    config_path: std::path::PathBuf,
}
```

For `catbox start` as a CLI command, embedded mode means the command keeps running while the local proxy is active. A plain embedded runtime cannot survive process exit.

## Startup Flow Learned From Android FFI

Android FFI startup does this:

1. Install rustls crypto provider.
2. Load config through `meow_config`.
3. Optionally mutate API address and secret.
4. Build raw config shared state for runtime API mutations.
5. Build proxy provider map.
6. Build rule provider map.
7. Build `Tunnel` from config resolver.
8. Set tunnel mode.
9. Install rules and proxies into the tunnel.
10. Spawn background tasks.
11. Start `meow-api` if `external-controller` is configured.
12. Start listeners or dispatch traffic in-process.
13. Keep task handles for shutdown.

The key reusable sequence is:

```rust
let config = meow_config::load_config(&config_path).await?;

let tunnel = meow_tunnel::Tunnel::new(config.dns.resolver.clone());
tunnel.set_mode(config.general.mode);
tunnel.update_rules(config.rules);
tunnel.update_proxies(config.proxies);
tunnel.spawn_background_tasks();
```

Then API server:

```rust
let api_server = meow_api::ApiServer::new(
    tunnel.clone(),
    api_addr,
    config.api.secret.clone(),
    config_path,
    raw_config,
    log_tx,
    proxy_providers,
    rule_providers,
    listeners_for_api,
);

let handle = tokio::spawn(async move {
    if let Err(err) = api_server.run().await {
        tracing::error!("API server error: {}", err);
    }
});
```

## Listener Strategy For catbox

Android FFI deliberately does not run SOCKS/HTTP loopback listeners because Android traffic enters through TUN and `tun2socks` dispatches flows directly into `meow_tunnel::tcp::handle_tcp`.

catbox should not copy that part. catbox is a desktop CLI/TUI tool and should expose local loopback listeners.

For catbox MVP:

- Keep generated config with `mixed-port`.
- Let `meow-config` create listener definitions from config.
- Start `meow_listener::MixedListener` from `config.listeners.named`.
- Start `meow_api::ApiServer` from `config.api.external_controller`.
- Do not use `tun2socks.rs`.
- Do not use Android `protect.rs`.
- Do not strip listener fields from config.
- Do not inject Android fake-IP DNS unless catbox later implements TUN mode.

Expected catbox embedded startup:

```rust
let config = meow_config::load_config(path).await?;
let tunnel = meow_tunnel::Tunnel::new(config.dns.resolver.clone());
tunnel.set_mode(config.general.mode);
tunnel.update_rules(config.rules);
tunnel.update_proxies(config.proxies);
tunnel.spawn_background_tasks();

for listener in &config.listeners.named {
    if listener.listener_type == meow_config::ListenerType::Mixed {
        let addr = format!("{}:{}", listener.listen, listener.port).parse()?;
        let mixed = meow_listener::MixedListener::new(
            tunnel.clone(),
            addr,
            listener.name.clone(),
        );
        handles.push(tokio::spawn(async move {
            if let Err(err) = mixed.run().await {
                tracing::error!("Mixed listener error: {}", err);
            }
        }));
    }
}
```

The exact constructor chain should mirror `meow-app/src/main.rs`, including sniffer/auth/max-connection wiring when those features are enabled.

## Shutdown Flow

Android FFI shutdown:

1. Stops tun2socks.
2. Clears socket protector.
3. Takes engine state out of the mutex.
4. Aborts every spawned task handle.

catbox shutdown should:

1. Drop or take the active `EmbeddedMeowRuntime`.
2. Abort listener/API/background task handles.
3. Remove active runtime state under `~/.catbox/runtime`.
4. Close/clear status in TUI.

MVP can use task aborts. Later versions can add graceful shutdown channels if `meow-rs` exposes them.

## Config Validation

Android FFI validates YAML in-process:

```rust
meow_config::load_config_from_str(&yaml).await
```

catbox should replace `meow -f <config> -t` with:

```rust
meow_config::load_config(path).await?;
```

or:

```rust
meow_config::load_config_from_str(yaml).await?;
```

This removes the external binary requirement and keeps validation consistent with embedded runtime startup.

## Runtime Status

Android FFI reads traffic from:

```rust
tunnel.statistics().snapshot()
```

catbox can expose local runtime status directly from embedded state:

- active or inactive,
- upload/download counters,
- active connection count,
- proxy map from `tunnel.proxies()`,
- API reachability if API server is enabled,
- generated config path.

catbox can still keep the HTTP API for check and Web UI compatibility. The API is useful even when runtime is embedded because it gives a stable internal control/query path.

## What Not To Copy

Do not copy:

- JNI entry points.
- Android global `SocketProtector` logic.
- TUN file descriptor handling.
- `tun2socks.rs`.
- Android fake-IP DNS injection.
- Android `HOME_DIR` globals.
- `mimalloc` unless profiling shows local desktop benefit.
- Direct in-process TCP dispatch via `meow_tunnel::tcp::handle_tcp` for desktop MVP.

catbox needs loopback mixed listener, not Android TUN dispatch.

## Required catbox Changes

Replace current child-process runtime in stages:

1. Add path dependencies on `meow-rs` crates.
2. Create `src/meow_embedded.rs`.
3. Move current generated YAML validation from external `meow -t` to `meow_config::load_config`.
4. Implement `EmbeddedMeowRuntime::start(config_path)`.
5. Implement `EmbeddedMeowRuntime::shutdown()`.
6. Store active runtime state under `~/.catbox/runtime/active.json`.
7. Implement foreground `catbox start`.
8. Remove child-process runtime and managed meow binary download logic.

## CLI Runtime Decision

Embedding creates a process lifetime question for `catbox start`.

If `catbox start` starts embedded meow and then exits, the local proxy stops immediately. The MVP makes this behavior explicit:

- `catbox start <target>` owns embedded meow in the foreground process.
- The command prints the local proxy address and Web UI URL.
- Ctrl-C stops embedded meow and clears active state.

CLI behavior:

- `catbox start <target>` should resolve the selector, generate config, validate config, start embedded meow, wait for readiness, and block until Ctrl-C.
- `catbox check <target>` should read `active.json` and verify it matches the selected endpoint.
- `catbox export <target>` should generate the same client config without starting the runtime.

This avoids a misleading command that appears to succeed but leaves no running local proxy.

## Foreground Runtime Contract

State:

```text
~/.catbox/
  runtime/
    active.json
```

Responsibilities:

- Own one active embedded `meow-rs` runtime for MVP.
- Write active state after startup.
- Report API address, mixed listener address, and current profile/server/endpoint.
- Remove active state on shutdown.
- Refuse to control unrelated processes.

The external CLI remains small for users. No hidden daemon command is required for the current MVP.
