# catbox Design Assessment

## Executive Summary

The requested product direction is now specific enough for review and implementation planning.

The previous largest server-side decision is resolved for MVP: remote servers should run Xray-core VLESS over TLS with XTLS Vision, and local clients should use matching `meow-rs` VLESS Vision outbound profiles. This avoids the current `meow-rs` REALITY gap while keeping Xray-core as the remote server runtime.

## What Is Clear

- `catbox` should be implemented in Rust.
- The repository should live at `/Users/jjy/Workspace/catbox` and use git.
- Comments and documentation in the repository should be in English.
- `catbox` without arguments should open the interactive UI.
- The external CLI should be intentionally small: `setup`, `connect`, `disconnect`, and `diagnose`.
- Setup/connect/disconnect selectors should feel similar to SSH for target addressing.
- `diagnose` should be the main scripted verification path.
- `~/.catbox` is the local state root.
- The TUI should prioritize status visibility, quick connect/disconnect, setup, and manual SSH inspection.
- `meow-rs` should be used for local client/runtime behavior.
- Remote servers should use Xray-core for the MVP.
- The product model should support multiple servers and multiple protocols.
- MVP protocol support is limited to Xray-core + VLESS over TLS with XTLS Vision.
- Profiles should be exportable as directly usable client files, including required connection secrets.

## Key Dependency Findings

From `/Users/jjy/Workspace/meow-rs`:

- The main binary is `meow`, but catbox embeds the crates directly instead of shelling out.
- Runtime config is YAML.
- A config can be validated in-process with `meow_config::load_config`.
- The upstream binary has service commands, but catbox MVP uses its own daemon process for CLI persistence.
- Linux service support uses systemd.
- macOS service support uses launchd.
- Runtime API exposes useful status endpoints, including proxies, traffic, connections, config, version, and delay probes.
- VLESS config support is client/outbound only.
- `meow-rs` currently rejects `reality-opts`, so REALITY is deferred.
- `meow-rs` supports the MVP path: VLESS outbound with `flow: xtls-rprx-vision`.
- The VLESS spec explicitly excludes inbound/server support.
- This is acceptable for MVP because remote VLESS inbound is provided by Xray-core, not by `meow-rs`.

## Design Decisions And Remaining Gaps

### 1. Server implementation strategy

Decision:

- Use Xray-core on the remote server.
- Use VLESS over TLS with XTLS Vision as the MVP protocol.
- Use `meow-rs` as the local VLESS outbound/client runtime.
- Keep the profile model protocol-neutral enough to add future protocols and server implementations.

Impact:

- Determines remote install scripts.
- Determines remote config schema.
- Determines export format.
- Determines status probing.
- Determines whether `catbox setup` can be self-contained.

Remaining work:

- Validate and refine the Xray-core TLS config template in `docs/specs/xray-vless-mvp.md`.
- Validate and refine how the UI and `diagnose` detect Xray installation and service status.

### 2. Remote operating system support

Decision:

- MVP `setup` targets Linux hosts with systemd.
- MVP architecture support is Linux `x86_64` and Linux `aarch64`.
- Remote setup requires root login or a sudo-capable user.

Remaining implementation detail:

- Define the exact sudo prompt handling and failure messages for non-root SSH sessions.
- Defer macOS/launchd remote setup unless explicitly needed.

### 3. SSH execution model

Decision:

- Shell out to OpenSSH for MVP remote execution.
- Let OpenSSH handle config aliases, identities, agents, jump hosts, and host key verification.
- Surface exact remote commands and output summaries in the UI operation log.

Remaining implementation detail:

- Define command escaping rules, stdin behavior for prompts, and how interactive sudo is represented in the CLI and UI.

### 4. Binary/install distribution

Decision:

- Remote servers download or receive Xray-core artifacts from official GitHub Releases.
- Use the current newest Xray-core GitHub release at setup time, including pre-releases when they are the newest release entry.
- Store the selected tag/asset in the profile.
- Do not auto-update remote Xray after setup.
- Verify Xray release assets against the matching `.dgst` `SHA2-256` value before installing.
- Embed `meow-rs` crates directly for the local runtime. Do not require or download a local `meow` binary.

Remaining implementation detail:

- Decide whether to expose a setup-time override for older Xray release tags.

### 5. Local runtime model

Decision:

- MVP embeds `meow-rs` in catbox.
- TUI mode owns the embedded runtime inside the interactive process.
- CLI mode uses a background catbox daemon process that embeds `meow-rs`; `catbox connect` starts or updates that daemon and returns.

Rationale:

- Embedded mode removes local binary discovery and keeps runtime state accessible to the TUI.
- A daemon process is still required for CLI persistence because an embedded runtime thread cannot survive process exit.
- See `docs/specs/local-runtime.md` for the full comparison.

### 6. Profile and secret format

Decision:

- Use TOML for editable local profiles.
- Keep required endpoint secrets in the profile/export for MVP so generated configs and direct exports are self-contained.
- Enforce `0700` for `~/.catbox` and `0600` for profile, generated config, and export files containing secrets.

Remaining implementation detail:

- Consider OS keychain or split secret storage after the MVP data model is stable.

### 7. Export/import contract

Decision:

- Directly usable export is the default and includes required connection secrets.
- Redacted export is explicit review/support mode.
- Export schema should be versioned as `catbox-profile-v1`.
- `import` is designed in the schema contract but is not part of the current external command boundary.

Remaining implementation detail:

- Decide whether encrypted export is required in MVP or can stay future work.
- Define exact file extension and conflict prompts when import is added.

### 8. Status semantics

Decision:

- `ssh`: reachable, unreachable, unknown.
- `remote_install`: installed, not initialized, unknown.
- `remote_service`: running, stopped, failed, unknown.
- `local`: connected, disconnected, error.
- `ping_ms`: TCP/SSH reachability latency.
- `delay_ms`: proxy delay from `meow-rs` delay endpoint when available.

The compact CLI status can still show one derived status column.

Remaining implementation detail:

- Define exact probe timeouts and cache staleness thresholds.

### 9. Interactive UI operation model

Decision:

- Use `ratatui` with `crossterm`.
- Build an operation layer independent from rendering.
- `catbox` opens the UI by default.
- `setup`, `connect`, `disconnect`, and `diagnose` are thin wrappers around the same operation layer.
- Edit opens `$EDITOR`.
- UI-only actions include list, edit, export, logs, SSH, and refresh.

Remaining implementation detail:

- Finalize exact keybindings and prompt rendering during UI implementation.

### 10. Diagnose contract and test strategy

Decision:

- `diagnose` is a first-class command and the primary e2e test gate.
- It validates profile/config, local runtime, remote Xray status, routed egress IP, and Google connectivity.
- It supports line-oriented progress output and explicit exit-code policy.
- Default IP and Google endpoint order is specified in `docs/specs/diagnose.md`.

Remaining implementation detail:

- Add mock endpoint injection for non-live tests.

### 11. Safety and rollback

Decision:

- Setup is idempotent through a catbox marker under `/opt/catbox/state/server.json`.
- catbox only overwrites catbox-managed paths unless the user explicitly adopts an existing install.
- Remote setup uses a transaction-style flow with rollback.
- Destructive UI actions require confirmation.

Remaining implementation detail:

- Removal is documented as a future UI action, not an MVP external command.

## Completeness Assessment

Current state: ready for user review and concrete Rust implementation planning.

Now covered:

- Interactive UI is the primary product surface.
- External commands are limited to `setup`, `connect`, `disconnect`, and `diagnose`.
- `diagnose` has a first-class contract and is the intended e2e test gate.
- MVP server/runtime decision is Xray-core + VLESS TLS with XTLS Vision remotely and `meow-rs` locally.
- The profile model supports multiple servers and multiple protocol endpoints.
- Xray release artifact verification uses `.dgst` SHA2-256 as a setup-time hard gate.

Proposed decisions ready for review:

- Remote OS target: Linux + systemd for MVP.
- Local runtime ownership: embedded `meow-rs`; TUI owns it directly, CLI uses a catbox daemon process.
- Xray-core source: official GitHub Releases, current newest release at setup time, no auto-update.
- Xray architecture scope: Linux x86_64 and aarch64 for MVP.
- Remote lifecycle: catbox-managed paths, marker file, transaction-style setup, rollback on failed update.
- Export policy: directly usable exports include required connection secrets by default.
- Testing: default tests use mocks; live tests are opt-in and gate on `catbox diagnose`.

Remaining gaps after review:

- Decide whether the MVP default self-signed certificate plus `skip-cert-verify` is acceptable, or whether user-provided certificates should be required.
- Decide whether export encryption is needed in MVP or can remain future work.
- Review and accept Rust module boundaries in `docs/plans/2026-06-07-catbox-mvp-implementation.md`.

Implementation readiness after decisions:

- Profile, diagnose, UI, remote lifecycle, and local runtime implementation can now be planned from the specs.
- `setup` can target Xray-core + VLESS TLS with XTLS Vision.
- `connect`, `disconnect`, and `diagnose` can be implemented around the embedded runtime and daemon IPC model.
- End-to-end routed connectivity no longer depends on `meow-rs` REALITY outbound support.

## Recommended Next Decision

Review the proposed MVP specs for:

1. Xray-core VLESS TLS with XTLS Vision remote setup.
2. Multi-server, multi-protocol profile schema.
3. Local `meow-rs` runtime ownership.
4. Remote setup rollback/removal behavior.
5. Final Rust implementation plan and test plan.

After those are written, implementation planning can move from product requirements to Rust module boundaries and command execution details.
