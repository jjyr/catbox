# catbox

catbox is planned as a Rust terminal UI with a small CLI surface for guided proxy profile and remote setup management.

The default experience is interactive:

```sh
catbox
```

The external command surface stays intentionally small:

```sh
catbox setup <ip>
catbox connect <name-or-ip>
catbox disconnect <name-or-ip>
catbox diagnose [name-or-ip]
```

The project depends on `meow-rs` at `/Users/jjy/Workspace/meow-rs` for local proxy runtime behavior.
Remote server provisioning uses [XTLS/Xray-core](https://github.com/XTLS/Xray-core).

catbox embeds `meow-rs` crates directly. It does not require a separate local `meow` binary. The TUI can own the embedded runtime while open, and CLI `connect` uses a catbox daemon process so the embedded runtime can survive after the command returns.

## Current Planning Status

This repository contains the Rust MVP implementation plus planning and specification documents.

Key finding: `meow-rs` supports VLESS outbound/client configurations with `flow: xtls-rprx-vision`, but explicitly does not ship a VLESS inbound/server. For the MVP, catbox should provision Xray-core VLESS over TLS on remote servers and generate matching local `meow-rs` VLESS Vision client profiles.

The long-term model should support multiple protocols and multiple servers. The MVP scope is intentionally narrower: Xray-core server plus VLESS over TLS with XTLS Vision.

See:

- `docs/requirements.md`
- `docs/design-assessment.md`
- `docs/specs/profile-model.md`
- `docs/specs/diagnose.md`
- `docs/specs/interactive-ui.md`
- `docs/specs/local-runtime.md`
- `docs/specs/meow-rs-embedded-runtime.md`
- `docs/specs/future-meow-rs-reality.md`
- `docs/specs/remote-lifecycle.md`
- `docs/specs/xray-vless-mvp.md`
- `docs/plans/2026-06-07-catbox-design-stabilization.md`
- `docs/plans/2026-06-07-catbox-mvp-implementation.md`
