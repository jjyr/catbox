# catbox MVP Implementation Plan

> Primary execution skill: `execute-plan`

**Goal:** Implement a Rust MVP where `catbox` opens an interactive UI, manages Xray-core VLESS TLS servers with XTLS Vision, runs a catbox-owned local `meow-rs` runtime, and verifies routes with `diagnose`.
**Non-Goals:** This plan does not add protocols beyond VLESS TLS with XTLS Vision or remote runtimes beyond Xray-core.
**Execution Context:** `/Users/jjy/Workspace/catbox`.
**Key References:**
- `docs/requirements.md`
- `docs/specs/xray-vless-mvp.md`
- `docs/specs/profile-model.md`
- `docs/specs/local-runtime.md`
- `docs/specs/meow-rs-embedded-runtime.md`
- `docs/specs/remote-lifecycle.md`
- `docs/specs/interactive-ui.md`
- `docs/specs/diagnose.md`

**Verification Gate:**
- `cargo fmt --all -- --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test`
- `catbox diagnose` in an opt-in live environment

---

## Task 1: Rust Project Skeleton

**Objective:** Create the Rust workspace and module boundaries.

**Files:**
- Create: `Cargo.toml`
- Create: `src/main.rs`
- Create: `src/lib.rs`

**Steps:**
1. Add CLI parsing with `clap`.
2. Add async runtime with `tokio`.
3. Add TUI dependencies with `ratatui` and `crossterm`.
4. Add serialization with `serde`, `serde_json`, and `toml`.
5. Add HTTP client with `reqwest`.
6. Define top-level modules: `cli`, `ui`, `ops`, `profile`, `runtime`, `remote`, `diagnose`, `xray`, `meow`, `error`.

**Done When:**
- `cargo test` runs an empty test suite.
- `catbox --help` shows only `setup`, `connect`, `disconnect`, and `diagnose`.

## Task 2: Profile Store

**Objective:** Implement `~/.catbox` storage and schema v1.

**Files:**
- Create: `src/profile/`

**Steps:**
1. Implement profile structs from `docs/specs/profile-model.md`.
2. Enforce permissions for profile and generated config files on Unix.
3. Implement selector resolution.
4. Implement redacted display helpers.
5. Add validation errors with actionable messages.

**Done When:**
- Unit tests cover parsing, validation, selector ambiguity, and redaction.

## Task 3: Xray Release Resolver

**Objective:** Resolve Xray-core release assets from GitHub Releases.

**Files:**
- Create: `src/xray/release.rs`

**Steps:**
1. Fetch release metadata from GitHub.
2. Map Linux `x86_64` and `aarch64` to Xray assets.
3. Select the newest release entry at setup time, including pre-releases.
4. Download and verify the matching `.dgst` sidecar using `SHA2-256`.
5. Cache artifacts under `~/.catbox/cache/xray/<tag>/`.

**Done When:**
- Unit tests cover asset mapping and release selection.
- HTTP tests use fixtures, not live GitHub, by default.

## Task 4: Remote Setup Operation

**Objective:** Implement idempotent Xray setup over OpenSSH.

**Files:**
- Create: `src/remote/`
- Create: `src/xray/config.rs`

**Steps:**
1. Implement command runner abstraction.
2. Implement OpenSSH shell-out runner.
3. Generate remote transaction plan.
4. Generate Xray VLESS TLS JSON config with `flow: xtls-rprx-vision`.
5. Implement marker handling and rollback plan.
6. Stream progress events to UI and CLI wrappers.

**Done When:**
- Mocked integration tests cover setup, update, failure, and rollback.

## Task 5: meow-rs VLESS Vision Compatibility

**Objective:** Ensure generated client configs stay within current `meow-rs` VLESS support.

**Files:**
- Create: `src/meow/config.rs`
- Test: generated config fixtures

**Steps:**
1. Generate VLESS configs with `tls: true` and `flow: xtls-rprx-vision`.
2. Do not emit `reality-opts`.
3. Include `skip-cert-verify: true` for generated self-signed TLS certificates.
4. Add tests that generated config passes embedded `meow_config::load_config` validation.

**Done When:**
- Embedded config validation passes for generated VLESS Vision YAML.
- A live Xray VLESS TLS endpoint can be reached through local `meow-rs`.

## Task 6: Local meow Runtime

**Objective:** Implement connect/disconnect for catbox-owned local `meow-rs`.

**Files:**
- Create: `src/runtime/`
- Modify: `src/meow/config.rs`

**Steps:**
1. Add path dependencies on the required `meow-rs` crates.
2. Generate local VLESS TLS client config with `flow: xtls-rprx-vision`.
3. Validate config with embedded `meow_config::load_config`.
4. Start the embedded runtime in TUI mode.
5. Add catbox daemon mode for CLI `connect` persistence.
6. Implement Unix socket IPC for connect, disconnect, status, and shutdown.
7. Write active state without killing unrelated processes.

**Done When:**
- Unit tests cover port selection and PID handling.
- Integration tests can use a fake `meow` process.

## Task 7: Diagnose

**Objective:** Implement `catbox diagnose [selector]`.

**Files:**
- Create: `src/diagnose/`

**Steps:**
1. Implement check result model.
2. Implement profile/config/runtime/remote checks.
3. Implement direct and routed egress IP checks.
4. Implement Google connectivity checks.
5. Implement JSON and human output.
6. Implement exit-code policy.

**Done When:**
- Unit tests cover result aggregation and egress policy.
- Integration tests can mock IP and Google endpoints.

## Task 8: Interactive UI

**Objective:** Implement `catbox` as the primary interface.

**Files:**
- Create: `src/ui/`

**Steps:**
1. Implement main table and details panel.
2. Implement operation log and progress events.
3. Wire setup/connect/disconnect/diagnose actions.
4. Wire edit/export/SSH/log actions.
5. Add UI smoke tests for startup and rendering.

**Done When:**
- `catbox` starts the UI.
- All MVP operations are reachable from the UI.

## Task 9: E2E Test Harness

**Objective:** Make tests use `diagnose` as the main verification path.

**Files:**
- Create: `tests/`

**Steps:**
1. Add unit and mocked integration suites to default `cargo test`.
2. Add opt-in live SSH/Xray test controlled by environment variables.
3. In live tests, run setup, connect, diagnose, and disconnect.
4. Assert `diagnose` exit code and key output markers.

**Done When:**
- Default tests do not require network or SSH.
- Live tests produce actionable failure output from `diagnose`.

## Review Notes

This plan is reviewable but should not be executed until these choices are accepted:

- MVP local runtime embeds `meow-rs` directly.
- CLI persistence is provided by a catbox daemon process, not by a `meow` child process.
- MVP Xray architectures are Linux x86_64 and aarch64.
- MVP Xray release source is GitHub Releases.
- MVP uses VLESS over TLS with XTLS Vision, not plain TCP VLESS.
- TUI mode owns the embedded runtime inside the interactive process.
