# catbox Requirements

## Goal

Build `catbox`, an interactive Rust terminal UI with a small CLI surface. It helps a user provision, inspect, connect to, disconnect from, diagnose, edit, and export proxy profiles with an SSH-like workflow.

The product should make routine proxy operations simple while preserving enough escape hatches for manual SSH inspection and repair.

catbox should support multiple servers and multiple proxy protocols in its model. The MVP implementation only needs one remote server implementation and one protocol family: Xray-core with VLESS over TLS and XTLS Vision.

The default user experience is `catbox`, which opens an interactive UI. Non-interactive commands are intentionally limited to setup, connect, disconnect, and diagnose.

## Primary Dependency

`catbox` depends on `meow-rs` at `/Users/jjy/Workspace/meow-rs`.

Relevant observed `meow-rs` capabilities:

- Rust workspace with reusable `meow-*` crates and a `meow` CLI binary in `crates/meow-app`.
- Config-driven runtime through embedded `meow-rs` crates.
- Config validation through embedded `meow_config::load_config`.
- Upstream service helpers exist in the `meow` binary, but catbox MVP uses its own daemon process.
- Local listeners: mixed, HTTP, SOCKS5, and TProxy.
- REST API, when `external-controller` is configured:
  - `GET /version`
  - `GET /proxies`
  - `GET /proxies/{name}`
  - `GET /proxies/{name}/delay?url=...&timeout=...`
  - `GET /configs`
  - `GET /traffic`
  - `GET /connections`
- VLESS outbound/client support in `proxies: [{ type: vless }]`.

Important observed limitation:

- `meow-rs/docs/specs/proxy-vless.md` states that VLESS inbound/server is out of scope: "VLESS inbound -- not shipping a VLESS server; subscription clients only."

Remote server requirement:

- MVP remote server implementation: [XTLS/Xray-core](https://github.com/XTLS/Xray-core).
- MVP protocol: VLESS over TLS with `flow: xtls-rprx-vision`.
- `meow-rs` remains the local client/runtime for generated VLESS Vision outbound profiles.
- REALITY support is deferred until `meow-rs` supports `reality-opts`.

## Interactive UI First

`catbox` without arguments opens the main interactive UI.

The UI is the primary place for:

- Profile list and status inspection.
- Server list and per-server endpoint inspection.
- Guided setup.
- Connect and disconnect.
- Diagnose.
- Edit profile.
- Export profile.
- SSH into a host for manual checks.
- View remote service status and logs.
- View local runtime state, API state, delay, and traffic.

## External Commands

External commands are thin wrappers over the same operation layer used by the UI. They exist for bootstrapping, quick connect/disconnect, and automated verification.

### `catbox setup <ip>`

Run the setup flow for a remote host. In an interactive terminal, this can open the same guided setup screens used by the UI. In scripted mode, it should accept flags later, but MVP can remain guided.

Expected behavior:

- Connect to the target using SSH-like behavior.
- Guide the user through setup with sensible defaults.
- Install or update Xray-core on the remote host for the MVP.
- Create or update a remote VLESS TLS inbound service through Xray-core.
- Generate required credentials such as a UUID, API secret, and local alias.
- Generate a self-signed TLS certificate for MVP defaults unless the user provides certificate paths.
- Download Xray-core from official releases and verify the downloaded asset against the release `.dgst` SHA2-256 digest before installing.
- Store a local profile under `~/.catbox`.
- Assign a simple random alias for later operations.
- Leave enough metadata to detect future status as running, stopped, or not initialized.

Required setup wizard inputs:

- SSH target: host/IP, optional user, SSH port, identity file or agent usage.
- Remote install method: download or install Xray-core for the target platform.
- Remote service settings: service name, install directory, config path, log path, listen port, firewall behavior.
- Server selection: create a new server entry or add a new protocol endpoint to an existing server entry.
- Protocol selection: VLESS TLS with XTLS Vision for MVP; future versions may add additional protocols and REALITY.
- TLS settings: generated self-signed certificate by default, or user-provided certificate and key paths.
- Local client settings: local mixed/SOCKS/HTTP port, API port, mode, DNS behavior.
- Profile export policy: directly usable export includes required connection secrets by default; redacted export is an explicit review/support mode.

### `catbox connect <name-or-ip>`

Start or switch the local `meow-rs` client to use a profile, server, or protocol endpoint.

Expected behavior:

- Resolve the argument to one profile/server endpoint by alias, ID prefix, host, or IP.
- Generate a local `meow-rs` config from the profile.
- Validate the config with embedded `meow_config::load_config`.
- Start or update the local catbox daemon runtime.
- Verify API reachability and proxy delay when possible.
- Record active connection state under `~/.catbox`.

### `catbox disconnect <name-or-ip>`

Disconnect the local runtime from a profile, server, or protocol endpoint.

Expected behavior:

- Resolve the target profile.
- Stop the matching TUI-owned runtime or daemon-owned runtime when controllable.
- Preserve the stored profile.
- Show final local state.

### `catbox diagnose [name-or-ip]`

Diagnose whether the current or selected route is usable.

Expected behavior:

- Resolve the selected profile/server/endpoint, or use the active connection when no selector is provided.
- Validate the stored profile and generated configs.
- Check local `meow-rs` runtime state and API reachability.
- Check remote SSH, Xray-core install marker, service status, configured port, and generated config when SSH metadata is available.
- Test direct and routed egress IP using multiple IP-check endpoints.
- Decide whether the routed egress IP is qualified against profile expectations.
- Test Google connectivity through the route.
- Print line-oriented progress with per-check status markers and a short final conclusion.
- Exit non-zero when required checks fail.

`diagnose` is the primary command used by automated tests for end-to-end verification. Tests should assert the exit code and key output markers.

## TUI Design Requirements

Primary screen:

- Profile/server table as the main focus.
- Status, ping, proxy delay, local connection state, and remote service state visible without opening details.
- Keyboard-first navigation.
- Fast actions for connect, disconnect, diagnose, setup, edit, export, SSH, logs, and refresh.

Suggested layout:

- Left/main: sortable profile table.
- Right/details: selected profile details, recent checks, service summary, local runtime summary.
- Bottom/action bar: available actions and current operation progress.
- Modal wizard: setup and export confirmation flows.
- Log pane: remote `journalctl`/service logs or local runtime logs.

Manual operations must be first-class:

- Open SSH shell to selected target.
- Run remote status checks.
- Tail remote logs.
- Show exact remote commands before destructive actions.

Edit and export are UI-first workflows:

- Edit opens `$EDITOR` from the UI action, falling back only when `$EDITOR` is unset.
- Export is available from the selected profile/server/endpoint detail view.
- A future external `import` command can be added when the export contract is finalized.

## Local State Requirements

Root directory: `~/.catbox`.

Proposed structure:

```text
~/.catbox/
  config.toml
  state.json
  profiles/
    <profile-id>.toml
  generated/
    <profile-id>/
      <server-id>/
        meow-client.yaml
        xray-server.json
  logs/
  exports/
```

Security requirements:

- `~/.catbox` should be `0700`.
- Profile files containing credentials should be `0600`.
- Exports containing credentials should warn and default to a safe path/mode.
- Secrets should be separated from display metadata where practical.

## Profile Data Model

Minimum profile fields:

```toml
id = "uuid"
name = "random-alias"
created_at = "RFC3339 timestamp"
updated_at = "RFC3339 timestamp"

[[servers]]
id = "uuid"
name = "random-server-alias"
host = "203.0.113.10"
ssh_user = "root"
ssh_port = 22

[servers.remote]
provider = "xray-core"
status = "unknown"
install_state = "unknown"
service_name = "catbox-xray"
install_dir = "/opt/catbox/xray"
config_path = "/usr/local/etc/catbox-xray/config.json"

[[servers.endpoints]]
id = "uuid"
name = "vless-main"
protocol = "vless"
port = 443
uuid = "uuid"
network = "tcp"
tls = true
servername = "203.0.113.10"
skip_cert_verify = true
udp = true
flow = "xtls-rprx-vision"

[local]
mixed_port = 7890
api_addr = "127.0.0.1:9090"
mode = "rule"
```

This is a starting model, not yet final.

## Non-Goals For The First Implementation

- Full multi-user profile sharing service.
- Cloud provider provisioning.
- Automatic domain registration or DNS management.
- Complex fleet orchestration.
- A custom SSH implementation unless shelling out to `ssh` is insufficient.
- Implementing a proxy protocol server inside `catbox` itself.
- Supporting non-Xray remote server implementations in the MVP.
- Supporting protocols other than VLESS in the MVP.

## Acceptance Criteria For The Planning Phase

- Requirements are written in English and stored in the project directory.
- Known dependency capabilities and blockers are documented.
- Missing design decisions are explicit.
- There is a concrete next-step plan for resolving blockers before implementation starts.
