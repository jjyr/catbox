# Profile Model Spec

## Goal

Define a local profile model that supports multiple servers and multiple protocol endpoints while keeping the MVP implementation focused on Xray-core + VLESS over TLS with XTLS Vision.

## Storage

Local state root:

```text
~/.catbox/
  config.toml
  state.json
  profiles/
    <profile-id>.toml
  generated/
    <profile-id>/
      <server-id>/
        xray-server.json
        meow-client.yaml
  logs/
  exports/
```

Permissions:

- `~/.catbox`: `0700`.
- Profile files containing secrets: `0600`.
- Generated configs containing secrets: `0600`.
- Exports are directly usable by default and contain the endpoint secrets required to connect. Export files should be `0600`.

## Concepts

Profile:

- User-facing collection of one or more servers.
- Owns default local runtime preferences.
- Export/import unit.

Server:

- Remote host reachable over SSH.
- Has one remote runtime provider, Xray-core for MVP.
- Owns one or more protocol endpoints.

Endpoint:

- Connectable protocol configuration.
- VLESS TLS with XTLS Vision for MVP.
- Future endpoint protocols may include Trojan, Shadowsocks, VMess, or other Xray/meow-compatible protocols.

Runtime:

- Local `meow-rs` process or service generated from one selected endpoint or a group of endpoints.

## TOML Shape

Example:

```toml
schema_version = 1
id = "profile-uuid"
name = "quiet-forest"
created_at = "2026-06-07T00:00:00Z"
updated_at = "2026-06-07T00:00:00Z"
default_server = "server-uuid"
default_endpoint = "endpoint-uuid"

[local]
runtime = "meow-rs"
mixed_port = 7890
api_addr = "127.0.0.1:9090"
mode = "rule"

[[servers]]
id = "server-uuid"
name = "blue-node"
host = "203.0.113.10"
ssh_user = "root"
ssh_port = 22

[servers.remote]
provider = "xray-core"
service_name = "catbox-xray"
install_dir = "/opt/catbox/xray"
config_path = "/usr/local/etc/catbox-xray/config.json"
marker_path = "/opt/catbox/state/server.json"

[servers.status]
ssh = "unknown"
install = "unknown"
service = "unknown"
last_checked_at = ""
ping_ms = 0

[[servers.endpoints]]
id = "endpoint-uuid"
name = "vless-main"
protocol = "vless"
enabled = true

[servers.endpoints.vless]
server = "203.0.113.10"
port = 443
uuid = "generated-uuid"
network = "tcp"
tls = true
servername = "203.0.113.10"
skip_cert_verify = true
udp = true
flow = "xtls-rprx-vision"
client_fingerprint = "chrome"

[servers.endpoints.vless.tls]
mode = "self-signed"
remote_certificate_path = "/usr/local/etc/catbox-xray/certs/server.crt"
remote_key_path = "/usr/local/etc/catbox-xray/certs/server.key"
```

## MVP Constraints

MVP parser and validation should enforce:

- `servers.remote.provider == "xray-core"`.
- `servers.endpoints.protocol == "vless"`.
- Every server has at least one endpoint.
- `default_server` and `default_endpoint` must reference existing entries when present.
- Endpoint names are unique within a server.
- Server names are unique within a profile.
- UUID secrets are not printed in normal list/status output.
- Generated self-signed TLS private keys are remote-only and must not be exported.

The schema intentionally allows multiple servers and endpoints even when the first setup wizard creates only one server and one VLESS endpoint.

## Selector Resolution

Commands accepting `<name-or-ip>` should resolve in this order:

1. Exact profile name.
2. Exact server name.
3. Exact endpoint name if unique globally.
4. Profile/server/endpoint path, such as `profile/server/endpoint`.
5. Server host or IP.
6. Prefix match on stable IDs.

If more than one target matches, catbox should display the candidates and ask for a more specific selector.

## Export Model

Export format should include:

- `schema_version`.
- Profile metadata.
- Server metadata.
- Endpoint connection details.
- Optional local runtime defaults.
- Endpoint secrets required for direct use.

Export modes:

- Directly usable export by default, including required endpoint secrets.
- Redacted export only when the user explicitly chooses review/support mode.
- Encrypted export in a later version.

Directly usable exports are sensitive and should be written with `0600` permissions. Redacted exports are useful for review and support but cannot be imported as a working connection without adding secrets.

## Import Contract

`catbox import <file>` is not part of the original MVP command list, but export should be designed as if import will exist.

Import should:

- Validate schema version.
- Reject unsupported remote providers or protocols unless `--allow-unsupported` is provided.
- Detect name conflicts.
- Preserve imported server IDs unless they conflict.
- Prompt before importing secrets.

## Status Cache

Cached status is advisory and must not be treated as source of truth.

Status values should be refreshed from probes:

- SSH reachability.
- Remote marker/config/service state.
- Local runtime state.
- `meow-rs` API state.
- Delay probe state.

The TUI can display cached values immediately and update rows as probes finish.
