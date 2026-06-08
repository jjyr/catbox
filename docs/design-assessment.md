# catbox Design Assessment

## Executive Summary

The MVP direction is now concrete: catbox is a guided Rust CLI for provisioning Xray-core VLESS over TLS servers and running a local embedded `meow-rs` client.

`catbox` without a subcommand opens the interactive profile dashboard. Commands that need a profile target open a small interactive selector when the target is omitted.

## What Is Clear

- Comments and documentation in the repository should be in English.
- Remote servers use Xray-core for the MVP.
- MVP protocol support is Xray-core + VLESS over TLS without XTLS Vision.
- Local clients use embedded `meow-rs` crates directly.
- The external CLI is `setup`, `list`, `start`, `check`, `export`, and `uninstall`.
- `start` runs the embedded `meow-rs` runtime in the foreground and stops on Ctrl-C.
- `start` prints the local proxy address and meow Web UI URL.
- `check` is the main scripted verification path.
- `export` writes directly usable client configs and does not export the remote TLS private key.
- `~/.catbox` is the local state root.
- `setup` does not require local public internet access; the local machine only needs SSH/SCP reachability to the target, while the remote host downloads Xray-core.

## Dependency Findings

From `/Users/jjy/Workspace/meow-rs`:

- Runtime config is YAML.
- Config can be validated in-process with `meow_config::load_config`.
- `meow-rs` provides the local REST API and built-in Web UI at `http://<api-addr>/ui`.
- `meow-rs` supports VLESS outbound/client configs.
- Live testing found the current `meow-rs` `flow: xtls-rprx-vision` path is not wire-compatible with Xray-core 26.6.1, so catbox does not enable Vision by default.
- `meow-rs` does not ship a VLESS inbound/server.
- `meow-rs` currently rejects `reality-opts`, so REALITY is deferred.

## Current Command Model

```sh
catbox setup <ip>
catbox list
catbox start [name-or-ip]
catbox check [name-or-ip]
catbox export [name-or-ip]
catbox uninstall [name-or-ip]
```

When `start`, `check`, `export`, or `uninstall` are missing a selector, catbox opens an interactive selector. The selector lists name, host IP, and the last cached ping latency, sorted alphabetically by name.

`catbox list` is a fast local-only list and does not run ping or SSH status checks.

## Runtime Model

Decision:

- MVP embeds `meow-rs` in catbox.
- `catbox start` owns the embedded runtime in the foreground process.
- There is no background catbox daemon in the current command model.
- Active runtime metadata is written under `~/.catbox/runtime` so another terminal can run `catbox check`.

Rationale:

- Foreground ownership is easier to reason about and removes the need for a separate disconnect command.
- Ctrl-C is the shutdown path.
- The meow Web UI remains available while `catbox start` is running.

## Status Semantics

`catbox list` shows local profile data only:

- `name`
- `id`
- `host`
- `endpoint`
- `port`

The profile dashboard opened by `catbox` shows live status:

- `name`
- `id`
- `host`
- `remote`
- `service`
- `ping`

The ping value is a TCP connect latency to the configured VLESS port. It is cached in the local profile and reused by selectors.

The dashboard renders immediately and refreshes cells asynchronously. Ping starts as `ping...`, remote/service start as `checking...`, and rows update as TCP and SSH marker probes finish. Remote marker probes are grouped by SSH target to avoid repeated checks for multiple local profiles pointing at the same host.

## Export Contract

Decision:

- Directly usable client export is the default.
- Export includes endpoint UUID and client-side TLS settings.
- Export does not include the remote TLS private key.
- Export files are written with owner-only permissions.

## Remote Lifecycle

Decision:

- Setup checks for existing catbox-managed remote state before installing.
- A usable remote deployment causes setup to skip.
- Partial catbox-managed remote state causes setup to fail and require `catbox uninstall <target>`.
- Clean redeploy is always uninstall followed by setup.
- Xray release assets are downloaded and verified against `.dgst` SHA2-256 on the remote host before installation.

## Testing

- `catbox check` is the e2e verification command.
- Unit tests should cover selector resolution, config generation, status mapping, and check aggregation.
- Live SSH tests should be opt-in.
