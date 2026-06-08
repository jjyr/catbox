# catbox Requirements

## Goal

Build `catbox`, a guided Rust CLI with a small command surface. It helps a user provision, inspect, start, check, and export proxy profiles with an SSH-like workflow.

The product should make routine proxy operations simple while preserving enough escape hatches for manual SSH inspection and repair.

catbox should support multiple servers and multiple proxy protocols in its model. The MVP implementation only needs one remote server implementation and one protocol family: Xray-core with VLESS over TLS.

Running `catbox` without a command opens the interactive profile dashboard. Commands that need a profile selector open an interactive terminal selector when the selector is omitted.

## Primary Dependency

`catbox` depends on `meow-rs` at `/Users/jjy/Workspace/meow-rs`.

Relevant observed `meow-rs` capabilities:

- Rust workspace with reusable `meow-*` crates and a `meow` CLI binary in `crates/meow-app`.
- Config-driven runtime through embedded `meow-rs` crates.
- Config validation through embedded `meow_config::load_config`.
- Upstream service helpers exist in the `meow` binary, but catbox MVP embeds `meow-rs` directly and runs the local runtime in the foreground for `catbox start`.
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
- MVP protocol: VLESS over TLS without `flow` by default.
- `meow-rs` remains the local client/runtime for generated VLESS outbound profiles.
- Live testing against Xray-core 26.6.1 found the current `meow-rs` Vision wire format incompatible with Xray's current `XtlsPadding` format, so `flow: xtls-rprx-vision` is deferred until `meow-rs` is updated.
- REALITY support is deferred until `meow-rs` supports `reality-opts`.

## Guided CLI First

The CLI should be usable without memorizing IDs:

- `catbox` opens an interactive profile dashboard with live ping and remote marker refresh.
- `catbox list` prints a fast local-only profile list and does not run ping or SSH status checks.
- `catbox start`, `catbox check`, `catbox export`, and `catbox uninstall` open an interactive selector when no target is provided.
- The selector lists name, host IP, and last ping latency in alphabetical order by name.
- `catbox start` keeps the embedded runtime in the foreground and stops on Ctrl-C.
- `catbox start` prints both the local proxy address and the meow Web UI URL.

## External Commands

External commands are thin wrappers over the same operation layer. They exist for bootstrapping, status inspection, starting the local runtime, exporting client config, and automated verification.

### `catbox setup <ip>`

Run the setup flow for a remote host. The MVP uses line-oriented guided output: each stage states what it is doing, then prints a success or failure marker before moving to the next stage.

Expected behavior:

- Connect to the target using SSH-like behavior.
- Guide the user through setup with sensible defaults.
- Install or update Xray-core on the remote host for the MVP.
- Create or update a remote VLESS TLS inbound service through Xray-core.
- Generate required credentials such as a UUID, API secret, and local alias.
- Generate a self-signed TLS certificate for MVP defaults unless the user provides certificate paths.
- Make the remote host download Xray-core from official releases and verify the downloaded asset against the release `.dgst` SHA2-256 digest before installing.
- Do not require the local machine to access GitHub or the public internet during setup; local setup traffic should be SSH/SCP to the target only.
- Store a local profile under `~/.catbox`.
- Assign a simple random alias for later operations.
- Leave enough metadata to detect future status as running, stopped, or not initialized.

Required setup wizard inputs:

- SSH target: host/IP, optional user, SSH port, identity file or agent usage.
- Remote install method: remote HTTPS download and install Xray-core for the target platform.
- Remote service settings: service name, install directory, config path, log path, listen port, firewall behavior.
- Server selection: create a new server entry or add a new protocol endpoint to an existing server entry.
- Protocol selection: VLESS TLS for MVP; future versions may add Vision, additional protocols, and REALITY.
- TLS settings: generated self-signed certificate by default, or user-provided certificate and key paths.
- Local client settings: local mixed/SOCKS/HTTP port, API port, mode, DNS behavior.
- Profile export policy: directly usable export includes required connection secrets by default; redacted export is an explicit review/support mode.

### `catbox list`

List saved catbox profiles without network checks.

Expected behavior:

- Read profiles from `~/.catbox/profiles`.
- Sort rows by profile name.
- Show `name`, `id`, `host`, `endpoint`, and `port`.
- Do not run TCP ping checks.
- Do not run SSH marker or service status checks.
- Return immediately from local profile data so scripting and quick inspection stay fast.

### `catbox`

Open the interactive profile dashboard.

Expected behavior:

- Read profiles from `~/.catbox/profiles`.
- Sort rows by profile name.
- Show `name`, `id`, `host`, `remote`, `service`, and `ping`.
- Render immediately with `ping...` and `checking...` placeholders, then update rows as probes finish.
- Refresh ping latency using a TCP connect probe to the configured VLESS port.
- Verify the remote catbox marker over SSH before reporting `installed/running`; if a catbox deployment exists on the host but belongs to a different local profile, show `not-initialized` with service `mismatch`.
- Group remote status probes by SSH target so multiple profiles on the same host share one marker check.
- Bound dashboard SSH checks with batch mode and a short connect timeout so one slow host does not block the whole TUI.
- `Enter` exits the dashboard and starts the selected profile.
- `u` exits the dashboard and uninstalls the selected profile.
- `r` refreshes dashboard checks.
- `q` or `Esc` exits the dashboard.
- Store the latest ping and remote status in the local profile cache as dashboard probes finish.

### `catbox start [name-or-ip]`

Start the local `meow-rs` client for a profile, server, or protocol endpoint.

Expected behavior:

- Resolve the argument to one profile/server endpoint by alias, ID prefix, host, or IP.
- If no argument is provided, open the interactive selector.
- Generate a local `meow-rs` config from the profile.
- Validate the config with embedded `meow_config::load_config`.
- Start the embedded runtime in the foreground.
- Verify API reachability and proxy delay when possible.
- Record active connection state under `~/.catbox`.
- Print the local proxy address and meow Web UI URL.
- Stop cleanly on Ctrl-C.

### `catbox export [name-or-ip]`

Export a directly usable client config.

Expected behavior:

- Resolve the selector or open the interactive selector.
- Generate a client-side meow config containing the endpoint secrets required to connect.
- Do not export the remote TLS private key.
- Write the export file with owner-only permissions by default.
- Support stdout output for scripting.

### `catbox uninstall [name-or-ip]`

Remove a catbox-managed remote deployment before a clean redeploy.

Expected behavior:

- Resolve the target from a local profile selector, open the interactive selector, or parse an explicit SSH target.
- Stop and disable `catbox-xray`.
- Remove the catbox-managed remote service file, Xray release directory, marker file, and Xray config/cert directory.
- When the target resolves to a local profile, delete the local profile file and generated configs after remote uninstall succeeds.
- If no remote catbox deployment exists, skip cleanly.

### `catbox check [name-or-ip]`

Check whether the current or selected route is usable.

Expected behavior:

- Resolve the selected profile/server/endpoint, or open the interactive selector when no selector is provided.
- Validate the stored profile and generated configs.
- Check local `meow-rs` runtime state and API reachability.
- Check remote SSH, Xray-core install marker, service status, configured port, and generated config when SSH metadata is available.
- Test direct and routed egress IP using multiple IP-check endpoints.
- Decide whether the routed egress IP is qualified against profile expectations.
- Test Google connectivity through the route.
- Print line-oriented progress with per-check status markers and a short final conclusion.
- Exit non-zero when required checks fail.

`check` is the primary command used by automated tests for end-to-end verification. Tests should assert the exit code and key output markers.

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
flow = ""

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
