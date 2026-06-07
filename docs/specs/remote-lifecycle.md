# Remote Lifecycle Spec

## Goal

Define safe remote setup, update, rollback, and future removal behavior for catbox-managed Xray-core servers.

## Principles

- Only modify catbox-managed paths.
- Prefer idempotent operations.
- Write new files before switching service state.
- Keep enough previous state to roll back a failed update.
- Show exact remote commands in the UI operation log.

## Managed Paths

Default paths:

```text
/opt/catbox/
  xray/
    releases/
      <tag>/
        xray
        geoip.dat
        geosite.dat
    current -> releases/<tag>
  state/
    server.json
  backup/
    <timestamp>/

/usr/local/etc/catbox-xray/
  config.json
  certs/
    server.crt
    server.key

/etc/systemd/system/catbox-xray.service
```

catbox should not overwrite `/usr/local/etc/xray/config.json` unless the user explicitly chooses to adopt an existing Xray install.

## Marker File

`/opt/catbox/state/server.json` records ownership:

```json
{
  "schema_version": 1,
  "managed_by": "catbox",
  "server_id": "server-uuid",
  "profile_id": "profile-uuid",
  "service_name": "catbox-xray",
  "config_path": "/usr/local/etc/catbox-xray/config.json",
  "current_release": "v26.6.1",
  "created_at": "2026-06-07T00:00:00Z",
  "updated_at": "2026-06-07T00:00:00Z"
}
```

Setup must refuse to overwrite non-catbox files unless the user confirms adoption.

## Setup Transaction

Remote setup stages:

1. Probe remote host.
2. Create directories.
3. Upload or download Xray release into a versioned release directory.
4. Verify the release asset against the `.dgst` `SHA2-256` value before extracting or installing.
5. Verify binary runs with `xray version`.
6. Generate or install TLS certificate and key under the catbox-managed config path.
7. Write candidate config to a temporary path.
8. Validate candidate config with Xray when supported.
9. Write or update systemd unit.
10. Atomically switch `current` symlink.
11. Move candidate config into place.
12. `systemctl daemon-reload`.
13. `systemctl restart catbox-xray`.
14. Verify service active and port listening.
15. Write marker file.

If any stage after backup fails, rollback should restore the previous service config and release symlink.

## Update Flow

Update is the same transaction as setup, but starts with:

- Read marker file.
- Confirm server ID matches local profile.
- Backup current config, marker, and symlink target.

Update should support:

- Xray release update.
- Endpoint config update.
- Service unit update.

## Rollback Flow

Rollback should:

1. Stop the service if the failed candidate is running.
2. Restore previous config.
3. Restore previous `current` symlink.
4. Restore previous marker file.
5. Reload systemd.
6. Start service.
7. Verify service active.

If rollback fails, catbox should report both the original failure and rollback failure, with manual recovery commands.

## Removal Flow

Removal is not an MVP external command, but the UI should eventually support it.

Remove should:

- Stop and disable `catbox-xray.service`.
- Remove `/etc/systemd/system/catbox-xray.service`.
- Remove catbox-managed config path.
- Optionally remove `/opt/catbox`.
- Preserve local profile unless user confirms deletion.

Removal must not delete adopted non-catbox Xray installs unless explicitly confirmed.

## Remote Status Commands

Recommended probes:

```sh
test -f /opt/catbox/state/server.json
/opt/catbox/xray/current/xray version
systemctl is-active catbox-xray
systemctl is-enabled catbox-xray
ss -ltnp
journalctl -u catbox-xray -n 100 --no-pager
```

The UI should show these commands and their output summaries.

## Test Strategy

Unit tests:

- Transaction state transitions.
- Rollback decision logic.
- Marker parsing.
- Remote command plan generation.

Integration tests:

- Use a local temporary directory to simulate remote filesystem writes.
- Use mocked command runner for systemd and SSH.
- Live SSH tests should be opt-in and use `catbox diagnose` as the final gate.
