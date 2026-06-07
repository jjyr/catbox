# Local Runtime Spec

## Goal

Define how catbox owns, starts, stops, validates, and observes the local `meow-rs` runtime.

## Runtime Options

### Option A: catbox-owned child process

catbox starts `meow -f <generated-config>` as a catbox-owned process and tracks it with a PID file.

Pros:

- No local privilege requirement.
- Does not mutate or conflict with a user's existing `meow` service.
- Easy to start/stop per profile.
- Easy to capture logs for the UI.
- Easier to test with fake processes.
- Fits the interactive UI model.

Cons:

- May stop when the user logs out, depending on process/session handling.
- Less OS-native than launchd/systemd.
- Needs stale PID and crash recovery.
- Not ideal for always-on proxy usage.

### Option B: local system service

catbox installs a local launchd/systemd service for its generated `meow-rs` config.

Pros:

- Survives terminal exits and user sessions.
- OS-native restart behavior.
- Better for always-on use.
- Logs integrate with system tooling.

Cons:

- More platform-specific code.
- May require elevated privileges or user service setup.
- Easier to collide with existing `meow` services.
- Harder to guarantee catbox only controls its own runtime.
- Slower and more invasive for MVP.

### Option C: embedded meow-rs runtime

catbox links `meow-rs` crates directly and starts the local proxy runtime inside the catbox process.

Pros:

- No external `meow` binary requirement.
- No managed binary download flow.
- Direct access to runtime status, counters, proxies, and task handles.
- Better fit for TUI-owned runtime.
- Keeps generated config validation in-process through `meow_config`.

Cons:

- Requires catbox to own process lifetime carefully.
- `catbox connect` cannot return while embedded runtime lives unless a daemon process owns it.
- Tighter coupling to `meow-rs` crate APIs.
- More compile-time dependencies and feature coordination.

## Decision

MVP uses Option C: embedded `meow-rs` runtime.

Ownership modes:

- TUI mode: the interactive `catbox` process owns the embedded runtime.
- CLI mode: `catbox connect` starts or updates a background catbox daemon that owns the embedded runtime.

Do not keep the `meow` child-process runtime or managed `meow` binary download as the final MVP path.

## Runtime Layout

Local state root:

```text
~/.catbox/
  runtime/
    catbox-daemon.pid
    catbox-daemon.sock
    daemon.log
    active.json
  generated/
    <profile-id>/
      <server-id>/
        meow-client.yaml
```

`active.json` stores:

```json
{
  "profile_id": "profile-uuid",
  "server_id": "server-uuid",
  "endpoint_id": "endpoint-uuid",
  "config_path": "~/.catbox/generated/profile/server/meow-client.yaml",
  "owner": "tui-or-daemon",
  "api_addr": "127.0.0.1:19090",
  "mixed_addr": "127.0.0.1:17890",
  "started_at": "2026-06-07T00:00:00Z"
}
```

## Port Defaults

Use catbox-specific defaults to avoid colliding with common proxy tools:

- Mixed listener: `127.0.0.1:17890`.
- API listener: `127.0.0.1:19090`.
- DNS listener: disabled by default for MVP.

If a port is occupied:

1. Check whether it belongs to the active catbox-owned process.
2. If yes, reuse or restart it.
3. If no, choose the next free port and persist it in profile/local config.

## `meow` Binary Resolution

There is no `meow` binary resolution in the embedded runtime path.

catbox depends on `meow-rs` crates directly. Generated config validation uses `meow_config::load_config` or `meow_config::load_config_from_str`.

## Connect Flow

`catbox connect <selector>` should:

1. Resolve selector to one endpoint.
2. Generate local `meow-rs` config.
3. Validate config with `meow_config::load_config`.
4. Ensure the catbox daemon is running for CLI mode, or use current TUI process for TUI mode.
5. Start or switch the embedded `meow-rs` runtime.
6. Write active runtime state.
7. Wait for local API `GET /version`, or use direct embedded state if API is disabled.
8. Verify selected proxy appears in embedded tunnel/API state.
9. Optionally run the fast subset of `diagnose`.

## Disconnect Flow

`catbox disconnect <selector>` should:

1. Resolve selector or active connection.
2. Send a disconnect request to the TUI runtime or daemon.
3. Abort/shutdown embedded runtime tasks.
4. Remove `active.json`.

Do not kill unrelated processes.

## Stale Runtime Recovery

On startup and before connect/disconnect:

- If daemon PID/socket exists but is unreachable, clear stale daemon state.
- If API is unreachable but embedded runtime state exists, show degraded state and offer restart.
- TUI runtime state is cleared when the TUI process exits unless it has handed off to daemon mode.

## Generated Config Shape

MVP generated client config should include:

- One VLESS TLS proxy endpoint with `flow: xtls-rprx-vision`.
- One `Proxy` select group.
- Mixed listener.
- Local API listener.
- Simple `MATCH,Proxy` rule.

DNS should stay conservative in MVP. Do not enable system DNS hijacking by default.

## Observability

catbox should capture:

- stdout/stderr logs.
- process exit status.
- local API status.
- selected endpoint delay.

The UI should expose the local log file path and a tail view.

## Test Strategy

Unit tests:

- Binary resolution.
- Port selection.
- Active state serialization.
- Stale PID handling.
- Config generation.

Integration tests:

- Start embedded runtime with a generated config on loopback ports.
- Validate generated config with `meow_config::load_config`.
- Use `catbox diagnose` as the main runtime verification path.
