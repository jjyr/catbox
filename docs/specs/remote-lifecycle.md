# Remote Lifecycle Spec

## Goal

Define safe remote setup, update, rollback, and uninstall behavior for catbox-managed Xray-core servers.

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

Setup must also refuse to overwrite an existing catbox deployment:

- If the marker, Xray binary, and service status show a usable deployment, setup skips remote installation and reports the matching local profile when one exists.
- If any catbox-managed path exists but the deployment is not usable, setup fails and tells the user to run `catbox uninstall <target>` before retrying.
- A clean redeploy is always `catbox uninstall <target>` followed by `catbox setup <target>`.

## Setup Transaction

Remote setup stages:

1. Probe remote host.
2. Check for an existing usable catbox deployment and skip setup when found.
3. Check for partial catbox-managed paths and fail until `catbox uninstall <target>` cleans them.
4. Create directories.
5. Download Xray release and `.dgst` on the remote host into a temporary directory.
6. Verify the release asset on the remote host against the `.dgst` `SHA2-256` value before extracting or installing.
7. Verify binary runs with `xray version`.
8. Generate or install TLS certificate and key under the catbox-managed config path.
9. Write candidate config to a temporary path.
10. Validate candidate config with Xray when supported.
11. Write or update systemd unit.
12. Atomically switch `current` symlink.
13. Move candidate config into place.
14. `systemctl daemon-reload`.
15. `systemctl restart catbox-xray`.
16. Verify service active and port listening.
17. Write marker file.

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

## Uninstall Flow

`catbox uninstall <name-or-ip>` is the required cleanup step before redeploying a host that already has catbox-managed remote state.

Uninstall should:

- Stop and disable `catbox-xray.service`.
- Remove `/etc/systemd/system/catbox-xray.service`.
- Remove catbox-managed config path.
- Remove catbox-managed Xray release and marker paths.
- Preserve local profile unless user confirms deletion.
- Skip cleanly when no catbox-managed remote deployment exists.

Uninstall must not delete adopted non-catbox Xray installs unless explicitly confirmed.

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
- Live SSH tests should be opt-in and use `catbox check` as the final gate.
