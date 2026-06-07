# Local Runtime Spec

## Goal

Define how catbox owns, starts, stops, validates, and observes the local embedded `meow-rs` runtime.

## Decision

MVP embeds `meow-rs` crates directly.

`catbox start [selector]` starts the local runtime in the foreground process. The command keeps running until Ctrl-C, then shuts the runtime down and clears active state.

There is no background catbox daemon in the current command model.

## Runtime Layout

Local state root:

```text
~/.catbox/
  runtime/
    active.json
  generated/
    <profile-id>/
      <server-id>/
        meow-client.yaml
```

`active.json` stores:

```json
{
  "profile_id": "profile-uuid",
  "server_id": "server-uuid",
  "endpoint_id": "endpoint-uuid",
  "config_path": "~/.catbox/generated/profile/server/meow-client.yaml",
  "owner": "cli",
  "owner_pid": 12345,
  "api_addr": "127.0.0.1:19090",
  "mixed_addr": "127.0.0.1:17890"
}
```

## Port Defaults

Use catbox-specific defaults to avoid colliding with common proxy tools:

- Mixed listener: `127.0.0.1:17890`.
- API listener: `127.0.0.1:19090`.
- Web UI: `http://127.0.0.1:19090/ui`.
- DNS listener: disabled by default for MVP.

If a port is occupied, startup should fail clearly. Automatic port migration can be added later after profile update prompts exist.

## Start Flow

`catbox start [selector]` should:

1. Resolve selector, or open the interactive selector when omitted.
2. Generate local `meow-rs` config.
3. Validate config with `meow_config::load_config`.
4. Start embedded `meow-rs` runtime in the foreground process.
5. Write active runtime state.
6. Wait for local API and mixed listener readiness.
7. Print local proxy address.
8. Print meow Web UI URL.
9. Wait for Ctrl-C.
10. Stop runtime tasks and remove `active.json`.

Do not kill unrelated processes.

## Generated Config Shape

MVP generated client config should include:

- One VLESS TLS proxy endpoint without `flow` by default.
- One `Proxy` select group.
- Mixed listener.
- Local API listener.
- Simple `MATCH,Proxy` rule.

DNS should stay conservative in MVP. Do not enable system DNS hijacking by default.

## Observability

catbox should expose:

- Local proxy address.
- Local API address.
- Web UI URL.
- Active runtime state.
- Selected endpoint delay when the API supports it.

## Test Strategy

Unit tests:

- Active state serialization.
- Config generation.
- Start/check result mapping.

Integration tests:

- Start embedded runtime with a generated config on loopback ports.
- Validate generated config with `meow_config::load_config`.
- Use `catbox check` as the main runtime verification path.
