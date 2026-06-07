# AGENTS.md

Project-specific guidance for agents working on catbox.

## Language

- Source comments, documentation, CLI help text, and user-facing copy in this repository should be written in English.
- Keep comments sparse and useful. Prefer documenting behavior, invariants, and operational risk over restating code.

## Project Intent

catbox is a Rust terminal UI with a small CLI surface that makes remote proxy setup and local connection management feel as simple as SSH. It uses `meow-rs` as the local proxy client/runtime dependency and Xray-core for MVP remote server provisioning.

## Dependency Context

- Primary dependency repository: `/Users/jjy/Workspace/meow-rs`.
- `meow-rs` currently provides VLESS outbound/client support, REST API endpoints, local listeners, service install commands, and runtime status APIs.
- `meow-rs` does not currently ship a VLESS inbound/server.
- Remote server provisioning uses Xray-core for the MVP.
- Design the data model for multiple protocols and multiple servers, but keep MVP implementation scope to Xray-core + VLESS over TLS with XTLS Vision.
- Product design is interactive UI first. Keep the external CLI small: `setup`, `connect`, `disconnect`, and `diagnose`.
- `diagnose` is the primary scripted verification path and should stay suitable for tests.

## Local State

- User data root: `~/.catbox`.
- Files containing secrets must be created with owner-only permissions.
- Exported profiles are directly usable by default and include required connection secrets; write them with owner-only permissions.
