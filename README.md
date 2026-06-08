# catbox

catbox is a Rust CLI for guided proxy profile and remote setup management.

Running without a command opens the interactive profile dashboard:

```sh
catbox
```

The external command surface stays intentionally small:

```sh
catbox setup <ip>
catbox list
catbox start [name-or-ip]
catbox check [name-or-ip]
catbox export [name-or-ip]
catbox uninstall [name-or-ip]
```

`catbox list` is intentionally a fast local-only list. It does not ping hosts or check remote service state.

The project depends on `meow-rs` at `/Users/jjy/Workspace/meow-rs` for local proxy runtime behavior.
Remote server provisioning uses [XTLS/Xray-core](https://github.com/XTLS/Xray-core).

catbox embeds `meow-rs` crates directly. It does not require a separate local `meow` binary. `catbox start` runs the embedded runtime in the foreground and shows both the local proxy address and the meow Web UI URL.

## Current Planning Status

This repository contains the Rust MVP implementation plus planning and specification documents.

Key finding: `meow-rs` supports VLESS outbound/client configurations, but explicitly does not ship a VLESS inbound/server. Its current `flow: xtls-rprx-vision` path is not wire-compatible with Xray-core 26.6.1 in live testing, so the MVP defaults to plain VLESS over TLS.

The long-term model should support multiple protocols and multiple servers. The MVP scope is intentionally narrower: Xray-core server plus VLESS over TLS.

See:

- `docs/requirements.md`
- `docs/design-assessment.md`
- `docs/specs/profile-model.md`
- `docs/specs/check.md`
- `docs/specs/interactive-ui.md`
- `docs/specs/local-runtime.md`
- `docs/specs/meow-rs-embedded-runtime.md`
- `docs/specs/future-meow-rs-reality.md`
- `docs/specs/remote-lifecycle.md`
- `docs/specs/xray-vless-mvp.md`
- `docs/plans/2026-06-07-catbox-design-stabilization.md`
- `docs/plans/2026-06-07-catbox-mvp-implementation.md`
