# Xray-core VLESS MVP Spec

## Goal

Provision remote Xray-core servers over SSH and generate matching local `meow-rs` VLESS TLS outbound profiles.

The MVP supports:

- Remote server runtime: Xray-core.
- Remote inbound protocol: VLESS over TLS.
- Local client runtime: `meow-rs`.
- Local outbound protocol: VLESS over TLS.
- Multiple servers in the catbox profile model.
- One or more VLESS endpoints per server, even if the first implementation creates only one endpoint per setup run.

## References

- Xray-core repository: https://github.com/XTLS/Xray-core
- Xray-core releases: https://github.com/XTLS/Xray-core/releases
- Xray VLESS inbound documentation: https://xtls.github.io/en/config/inbounds/vless.html
- Local `meow-rs` repository: `/Users/jjy/Workspace/meow-rs`
- `meow-rs` VLESS outbound spec: `/Users/jjy/Workspace/meow-rs/docs/specs/proxy-vless.md`

## Scope

In scope:

- Install Xray-core on a Linux server reachable over SSH.
- Create a catbox-managed Xray config with one VLESS TLS inbound.
- Install and manage an Xray systemd service.
- Generate a matching local `meow-rs` VLESS outbound config.
- Store server and endpoint metadata in `~/.catbox`.
- Display Xray install and service status in `catbox list` and `catbox check`.

Out of scope for MVP:

- Xray WebSocket, gRPC, H2, XHTTP, and HTTPUpgrade transports.
- Protocols other than VLESS.
- Remote runtimes other than Xray-core.
- Multi-user account management beyond catbox-generated endpoint entries.
- Firewall automation beyond explicit, confirmed commands.

Compatibility note:

- `meow-rs` supports VLESS outbound, but live testing found its current `flow: xtls-rprx-vision` wire format incompatible with Xray-core 26.6.1. The MVP therefore uses standard TLS without Vision or REALITY.

## Remote Requirements

Initial target:

- Linux host.
- systemd.
- SSH access.
- Root login or sudo-capable user.
- Public TCP port chosen by setup, defaulting to `443` only after conflict and permission checks.

Decisions:

- Xray binary source is the official Xray-core GitHub Releases page.
- Setup uses the current newest release entry returned by the releases page/API at install time.
- catbox does not auto-update Xray after setup.
- catbox stores the selected release tag and asset name in the profile/server metadata.
- The remote host downloads Xray release metadata, the selected asset, and the release-provided `.dgst` sidecar.
- The local machine must not need direct GitHub or public internet access during setup; it only needs SSH/SCP reachability to the target.
- catbox must verify downloaded artifacts with the release-provided `.dgst` sidecar on the remote host before installing.
- Digest verification must use the `SHA2-256` value from `.dgst`; MD5 and SHA1 are informational only.
- MVP remote OS/architecture support is Linux `x86_64` and Linux `aarch64`.

Open decisions:

- Whether to expose a setup-time override for older Xray release tags.

Current observation:

- As of 2026-06-07, GitHub release metadata returns `v26.6.1` as the first release entry and marks it as `prerelease: true`. Per product decision, catbox still treats the newest release entry as the setup default.

## Generated Xray Config

MVP server config shape:

```json
{
  "log": {
    "loglevel": "warning"
  },
  "inbounds": [
    {
      "tag": "catbox-vless-main",
      "listen": "0.0.0.0",
      "port": 443,
      "protocol": "vless",
      "settings": {
        "clients": [
          {
            "id": "generated-uuid",
            "level": 0,
            "email": "catbox-vless-main"
          }
        ],
        "decryption": "none"
      },
      "streamSettings": {
        "network": "tcp",
        "security": "tls",
        "tlsSettings": {
          "minVersion": "1.2",
          "certificates": [
            {
              "certificateFile": "/usr/local/etc/catbox-xray/certs/server.crt",
              "keyFile": "/usr/local/etc/catbox-xray/certs/server.key"
            }
          ]
        }
      }
    }
  ],
  "outbounds": [
    {
      "protocol": "freedom",
      "tag": "direct"
    },
    {
      "protocol": "blackhole",
      "tag": "blocked"
    }
  ]
}
```

Notes:

- The Xray VLESS inbound documentation uses `settings.clients` and requires VLESS `decryption` to be explicitly set to `"none"`.
- MVP uses TLS as the encrypting transport and omits VLESS `flow` by default.
- To keep `catbox setup <ip>` simple, setup generates a self-signed TLS certificate by default and configures the local `meow-rs` profile with `skip-cert-verify: true`.
- catbox may generate the self-signed certificate locally and upload it over SSH; setup should not require `openssl` to be installed on the remote host.
- The generated certificate should include the selected server host/IP and `servername` in SANs when possible, even though MVP clients use `skip-cert-verify: true`.
- The setup wizard should allow user-provided certificate and key paths later, but automated ACME/domain management is out of MVP scope.

## Generated meow-rs Client Config

MVP local proxy block:

```yaml
proxies:
  - name: catbox-vless-main
    type: vless
    server: 203.0.113.10
    port: 443
    uuid: generated-uuid
    network: tcp
    tls: true
    servername: 203.0.113.10
    skip-cert-verify: true
    udp: true

proxy-groups:
  - name: Proxy
    type: select
    proxies:
      - catbox-vless-main
      - DIRECT

rules:
  - MATCH,Proxy
```

This local config is compatible with current `meow-rs` VLESS outbound support because it does not require `flow` or `reality-opts`.

## Remote File Layout

Default catbox-managed paths:

```text
/opt/catbox/
  xray/
    xray
    geoip.dat
    geosite.dat
    VERSION
  state/
    server.json

/usr/local/etc/catbox-xray/
  config.json
  certs/
    server.crt
    server.key

/etc/systemd/system/catbox-xray.service
```

The exact paths should be configurable before implementation, but catbox must only overwrite files it created or files under a confirmed catbox-managed path. catbox should not overwrite `/usr/local/etc/xray/config.json` unless the user explicitly chooses to adopt an existing Xray install.

## Release Asset Selection

catbox should map remote OS/architecture to Xray release assets.

Initial mapping:

| Remote | Asset pattern |
|--------|---------------|
| Linux x86_64 / amd64 | `Xray-linux-64.zip` |
| Linux aarch64 / arm64 | `Xray-linux-arm64-v8a.zip` |

Unsupported hosts should fail before making remote changes.

Release metadata stored in profile/server state:

```toml
[servers.remote.xray_release]
tag = "v26.6.1"
asset = "Xray-linux-64.zip"
asset_digest = "sha256:..."
download_url = "https://github.com/XTLS/Xray-core/releases/download/v26.6.1/Xray-linux-64.zip"
installed_at = "2026-06-07T00:00:00Z"
```

Remote download strategy:

1. Run a remote `curl` or `wget` command over SSH to fetch release metadata from GitHub.
2. Parse the returned metadata locally to avoid requiring `jq` on the remote host.
3. Select the newest release entry at setup time unless `--xray-tag` is provided.
4. Select asset by OS/architecture.
5. Run remote `curl` or `wget` commands to download the selected asset and matching `.dgst` sidecar.
6. Verify SHA-256 on the remote host.
7. Extract and install the verified asset into a versioned catbox release directory.

Requirements:

- The target host needs outbound HTTPS access to GitHub releases.
- The target host needs `curl` or `wget`, `unzip` or `python3`, and `sha256sum` or `shasum`.
- There is no local download/cache fallback in the MVP.

Digest verification:

The Xray `.dgst` sidecar is a digest file rather than a detached public-key signature. catbox treats it as an official release checksum source and verifies the selected asset with SHA2-256.

1. Download the selected asset and its matching `.dgst` sidecar on the remote host.
2. Parse the `.dgst` file and require a `SHA2-256` line.
3. Compute SHA-256 over the downloaded asset bytes on the remote host.
4. Compare the computed value with the `.dgst` `SHA2-256` value using exact lowercase hex comparison after normalization.
5. Abort setup before any remote install or service mutation if digest verification fails or the `.dgst` sidecar is missing.

Observed `.dgst` shape from `Xray-linux-64.zip.dgst` for release `v26.6.1`:

```text
MD5= ...
SHA1= ...
SHA2-256= ...
SHA2-512= ...
```

## Setup Flow

`catbox setup <ip>` should:

1. Parse SSH target.
2. Connect over OpenSSH.
3. Detect OS, architecture, init system, existing Xray install, and port availability.
4. Ask for setup choices with defaults:
   - server alias,
   - SSH user and port,
   - VLESS listen port,
   - Xray-core release tag and asset,
   - TLS mode, defaulting to generated self-signed certificate,
   - local mixed/API ports,
   - export secret policy.
5. Generate endpoint UUID, TLS certificate if needed, and profile IDs.
6. Download and verify Xray release asset against `.dgst` SHA2-256 on the remote host.
7. Write Xray config to a catbox-managed path.
8. Install or update `catbox-xray.service`.
9. Start or restart the service.
10. Verify service status.
11. Generate and validate local `meow-rs` config.
12. Store profile state under `~/.catbox`.

## Status Detection

Remote status probes:

- SSH reachability: OpenSSH connection check.
- Initialized: catbox marker file exists and validates.
- Xray binary: `xray version` or managed binary path exists.
- Service state: `systemctl is-active catbox-xray`.
- Config state: managed config path exists and matches stored endpoint IDs.
- Port state: listen socket exists for configured inbound port.

Derived status:

- `not initialized`: SSH succeeds, but catbox marker/config/service is absent.
- `running`: marker exists and systemd service is active.
- `stopped`: marker exists and systemd service is inactive.
- `mismatch`: a catbox deployment exists on the host, but the remote marker profile/server IDs do not match the local profile row.
- `failed`: marker exists and systemd reports failed or config validation fails.
- `unknown`: SSH or status command cannot complete.

Local status probes:

- `meow` process or service owned by catbox.
- REST API `GET /version`.
- REST API `GET /proxies/{name}`.
- Delay probe when available.

## Multi-Server Behavior

The MVP setup flow creates or updates one server entry at a time. The profile schema must still support:

- Multiple server entries in one profile.
- Multiple VLESS endpoints under one server.
- Selecting a default endpoint for `catbox start`.
- Explicit endpoint addressing for later commands.

Suggested selectors:

```text
catbox start <profile>
catbox start <server>
catbox start <server>/<endpoint>
catbox start <host-or-ip>
```

Ambiguous selectors should produce a short disambiguation table instead of guessing.

## Security Notes

- MVP uses VLESS over TLS rather than plain TCP VLESS.
- Endpoint UUIDs and exported profiles containing UUIDs are secrets.
- Generated TLS private keys stay on the remote server profile/config path.
- Directly usable exports include endpoint UUIDs and local TLS verification settings, but not the remote TLS private key.
- Profile files containing endpoint secrets must be owner-readable only.

## Verification

Implementation should eventually verify:

- Generated Xray JSON parses.
- `xray -test -config <path>` succeeds when Xray supports the test flag on the target version.
- Generated `meow-rs` YAML passes embedded `meow_config::load_config` validation.
- Generated `meow-rs` YAML uses VLESS TLS without `flow` and does not contain `reality-opts`.
- Xray release artifacts are verified against `.dgst` SHA2-256 before installation.
- `systemctl is-active catbox-xray` returns `active` after setup.
- `catbox list` shows `running` for a reachable new server.
- `catbox start <name>` starts the local embedded `meow-rs` runtime in the foreground and prints the local proxy and Web UI addresses.
- `catbox check <name>` verifies the active route through the local API.
