# catbox Design Stabilization Plan

> Primary execution skill: `execute-plan`

**Goal:** Resolve the open design decisions that block an execution-ready catbox implementation plan.
**Non-Goals:** This plan does not implement the Rust terminal UI, CLI wrappers, or `meow-rs` changes.
**Execution Context:** `/Users/jjy/Workspace/catbox` on the current git repository.
**Key References:**
- `docs/requirements.md`
- `docs/design-assessment.md`
- `docs/specs/diagnose.md`
- `docs/specs/interactive-ui.md`
- `docs/specs/local-runtime.md`
- `docs/specs/future-meow-rs-reality.md`
- `docs/specs/remote-lifecycle.md`
- `docs/plans/2026-06-07-catbox-mvp-implementation.md`
- `/Users/jjy/Workspace/meow-rs/README.md`
- `/Users/jjy/Workspace/meow-rs/docs/specs/proxy-vless.md`
- `/Users/jjy/Workspace/meow-rs/crates/meow-app/src/main.rs`
- `/Users/jjy/Workspace/meow-rs/crates/meow-api/src/routes.rs`

**Verification Gate:**
- `git -C /Users/jjy/Workspace/catbox status --short`
- Manual review that every blocking design gap in `docs/design-assessment.md` has either a decision or a tracked follow-up.

---

## Task 1: Specify Xray-core VLESS MVP

**Objective:** Make the chosen Xray-core + VLESS TLS with XTLS Vision server strategy implementation-ready.

**Files:**
- Modify: `docs/design-assessment.md`
- Modify: `docs/requirements.md`
- Modify: `docs/specs/xray-vless-mvp.md`

**Context Notes:**
- `meow-rs` currently supports VLESS outbound/client only.
- MVP remote server provisioning uses Xray-core.
- MVP protocol is VLESS over TLS with XTLS Vision.
- `meow-rs` supports the MVP client config because it does not require `reality-opts`.

**Steps:**
1. Define Xray-core install and update flow.
2. Define generated Xray VLESS TLS inbound config.
3. Define generated `meow-rs` VLESS Vision outbound config.
4. Define how the UI and `diagnose` detect `not initialized`, `stopped`, `failed`, and `running`.

**Verification:**
- Confirm that `docs/specs/xray-vless-mvp.md` contains concrete templates and status probes.

**Done When:**
- `setup <ip>` has a real server target that can be automated.

## Task 2: Define Profile Schema v1

**Objective:** Make local profile storage and export/import behavior precise.

**Files:**
- Modify: `docs/requirements.md`
- Modify: `docs/specs/profile-model.md`

**Context Notes:**
- User state lives under `~/.catbox`.
- Export without import is not operationally complete.
- Secret handling must be explicit.

**Steps:**
1. Decide TOML/JSON/YAML for editable profiles and portable exports.
2. Define schema versioning.
3. Model multiple servers per profile.
4. Model multiple protocol endpoints per server.
5. Separate stable identity fields, SSH fields, remote service fields, proxy credentials, local runtime settings, and cached status.
6. Define file permissions and validation rules.
7. Define UI export modes and add a matching future import contract.

**Verification:**
- Profile examples validate against the written schema by inspection.
- Every CLI command can identify which profile fields it reads or writes.

**Done When:**
- Implementation can create structs and serializers without inventing fields.

## Task 3: Define Local Runtime Ownership

**Objective:** Decide how catbox starts, stops, validates, and observes local `meow-rs`.

**Files:**
- Modify: `docs/specs/local-runtime.md`
- Modify: `docs/requirements.md`

**Context Notes:**
- `meow-rs` supports config validation, local listeners, service install/status, and REST API endpoints.
- catbox should not accidentally mutate a user's unrelated `meow` setup.

**Steps:**
1. Choose whether v1 uses one catbox-owned process or a service.
2. Define generated config paths under `~/.catbox/generated/<id>/client.yaml`.
3. Define port allocation and conflict behavior.
4. Define connect, disconnect, and status checks.
5. Define how API secret and `external-controller` are generated.

**Verification:**
- `connect` and `disconnect` have deterministic process/service behavior.
- The plan explains how to recover from stale PID files or a crashed local runtime.

**Done When:**
- CLI implementation can manage local `meow` without touching unrelated processes.

## Task 4: Define SSH and Remote Execution Contract

**Objective:** Make remote setup safe, idempotent, and debuggable.

**Files:**
- Modify: `docs/specs/remote-lifecycle.md`
- Modify: `docs/requirements.md`

**Context Notes:**
- The CLI should feel like SSH.
- The TUI should support manual SSH checks and operations.

**Steps:**
1. Decide OpenSSH shell-out vs Rust SSH library.
2. Define target parsing: `[user@]host[:port]`, `-i`, config aliases, and raw IP behavior.
3. Define remote marker paths, service names, config paths, and log paths.
4. Define sudo behavior and prompts.
5. Define rollback and retry behavior for partial setup.

**Verification:**
- A failed setup can be retried without overwriting unrelated files.
- The TUI can show every remote command and stream output.

**Done When:**
- `setup <ip>` has a deterministic remote command sequence.

## Task 5: Define Interactive UI Operation Model

**Objective:** Make `catbox` without arguments the primary product experience while keeping a small scriptable command surface.

**Files:**
- Modify: `docs/specs/interactive-ui.md`
- Modify: `docs/requirements.md`

**Context Notes:**
- The UI priority is status visibility, fast connect/disconnect, diagnose, and manual SSH operations.
- External commands are limited to `setup`, `connect`, `disconnect`, and `diagnose`.

**Steps:**
1. Define operation result models for setup, connect, disconnect, diagnose, edit, export, refresh, SSH, and logs.
2. Define UI screens and keyboard actions.
3. Define how long-running operations report progress and errors.
4. Define which operations need confirmation.
5. Define how `$EDITOR` is invoked from the UI.
6. Define how external commands call the same operation layer.

**Verification:**
- Every UI action maps to an internal operation that can be tested without rendering.
- The only external commands are `setup`, `connect`, `disconnect`, and `diagnose`.

**Done When:**
- Rust implementation can be split into core command modules and a TUI layer cleanly.

## Task 6: Define Diagnose Contract

**Objective:** Make `catbox diagnose` the primary user-facing diagnostic and automated verification command.

**Files:**
- Modify: `docs/specs/diagnose.md`
- Modify: `docs/requirements.md`
- Modify: `docs/design-assessment.md`

**Context Notes:**
- Diagnose should prove that the current or selected route can reach the public internet.
- Diagnose should check egress IP quality and Google connectivity.
- Tests should prefer invoking `catbox diagnose` over duplicating internal checks.

**Steps:**
1. Define check phases: profile, generated configs, local runtime, remote Xray, egress IP, Google connectivity.
2. Define direct vs routed request behavior.
3. Define default IP-check endpoints and fallback order.
4. Define what `ip_qualified` means.
5. Define JSON schema, human output, and exit-code policy.
6. Define which test suites call diagnose and what they assert.

**Verification:**
- `docs/specs/diagnose.md` has enough detail to implement line-oriented output and test assertions.

**Done When:**
- Automated e2e tests can use `catbox diagnose` as their main success gate.

## Next Step

Review Tasks 1 through 6 and the MVP implementation plan, then either revise the specs or execute `docs/plans/2026-06-07-catbox-mvp-implementation.md`.
