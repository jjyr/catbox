# catbox MVP Implementation Plan

> Primary execution skill: `execute-plan`

**Goal:** Implement a Rust MVP where `catbox` provides guided CLI commands, opens an interactive selector when a command target is omitted, manages Xray-core VLESS TLS servers, runs a catbox-owned local `meow-rs` runtime, and verifies routes with `check`.
**Non-Goals:** This plan does not add protocols beyond VLESS TLS or remote runtimes beyond Xray-core. XTLS Vision and REALITY are deferred compatibility work.
**Execution Context:** `/Users/jjy/Workspace/catbox`.
**Key References:**
- `docs/requirements.md`
- `docs/specs/xray-vless-mvp.md`
- `docs/specs/profile-model.md`
- `docs/specs/local-runtime.md`
- `docs/specs/meow-rs-embedded-runtime.md`
- `docs/specs/remote-lifecycle.md`
- `docs/specs/interactive-ui.md`
- `docs/specs/check.md`

**Verification Gate:**
- `cargo fmt --all -- --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test`
- `catbox check` in an opt-in live environment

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
3. Add selector UI dependencies with `ratatui` and `crossterm`.
4. Add serialization with `serde`, `serde_json`, and `toml`.
5. Add HTTP client with `reqwest`.
6. Define top-level modules: `cli`, `ui`, `ops`, `profile`, `runtime`, `remote`, `check`, `xray`, `meow`, `error`.

**Done When:**
- `cargo test` runs an empty test suite.
- `catbox --help` shows only `setup`, `list`, `start`, `check`, `export`, and `uninstall`.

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
4. Generate Xray VLESS TLS JSON config without `flow` by default.
5. Implement marker handling and rollback plan.
6. Stream progress events to UI and CLI wrappers.

**Done When:**
- Mocked integration tests cover setup, update, failure, and rollback.

## Task 5: meow-rs VLESS Compatibility

**Objective:** Ensure generated client configs stay within current `meow-rs` VLESS support.

**Files:**
- Create: `src/meow/config.rs`
- Test: generated config fixtures

**Steps:**
1. Generate VLESS configs with `tls: true` and no `flow` by default.
2. Do not emit `reality-opts`.
3. Include `skip-cert-verify: true` for generated self-signed TLS certificates.
4. Add tests that generated config passes embedded `meow_config::load_config` validation.

**Done When:**
- Embedded config validation passes for generated VLESS TLS YAML.
- A live Xray VLESS TLS endpoint can be reached through local `meow-rs`.

## Task 6: Local meow Runtime

**Objective:** Implement foreground start for catbox-owned local `meow-rs`.

**Files:**
- Create: `src/runtime/`
- Modify: `src/meow/config.rs`

**Steps:**
1. Add path dependencies on the required `meow-rs` crates.
2. Generate local VLESS TLS client config without `flow` by default.
3. Validate config with embedded `meow_config::load_config`.
4. Start the embedded runtime in foreground CLI mode.
5. Print the local proxy address and meow Web UI URL.
6. Write active state without killing unrelated processes.

**Done When:**
- Unit tests cover port selection and PID handling.
- Integration tests can use a fake `meow` process.

## Task 7: Check

**Objective:** Implement `catbox check [selector]`.

**Files:**
- Create: `src/diagnose.rs`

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

## Task 8: Interactive Selector

**Objective:** Implement the selector UI used by target-less commands.

**Files:**
- Create: `src/ui/`

**Steps:**
1. Implement a compact profile table.
2. Sort candidates by profile name.
3. Show profile name, host IP, and cached ping latency.
4. Support Up/Down selection, Enter to accept, and Esc/q to cancel.
5. Wire start/check/export/uninstall to use the selector when no target is provided.

**Done When:**
- Target-less commands open the selector.
- `catbox` without a subcommand opens the profile dashboard.

## Task 9: E2E Test Harness

**Objective:** Make tests use `check` as the main verification path.

**Files:**
- Create: `tests/`

**Steps:**
1. Add unit and mocked integration suites to default `cargo test`.
2. Add opt-in live SSH/Xray test controlled by environment variables.
3. In live tests, run setup, start, and check.
4. Assert `check` exit code and key output markers.

**Done When:**
- Default tests do not require network or SSH.
- Live tests produce actionable failure output from `check`.

## Review Notes

This plan is reviewable but should not be executed until these choices are accepted:

- MVP local runtime embeds `meow-rs` directly.
- CLI runtime persistence is explicit foreground process lifetime, not a `meow` child process.
- MVP Xray architectures are Linux x86_64 and aarch64.
- MVP Xray release source is GitHub Releases.
- MVP uses VLESS over TLS, not plain TCP VLESS.
- `catbox start` owns the embedded runtime inside the foreground process.
