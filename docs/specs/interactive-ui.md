# Interactive UI Spec

## Goal

Make `catbox` without arguments the primary product experience.

The UI should let users inspect status, setup servers, connect, disconnect, diagnose, edit, export, SSH into hosts, and inspect logs without needing to remember subcommands.

## External Command Boundary

The external CLI is intentionally small:

```sh
catbox
catbox setup <ip>
catbox connect <name-or-ip>
catbox disconnect <name-or-ip>
catbox diagnose [name-or-ip]
```

Everything else should be available through the interactive UI.

UI-only workflows for MVP:

- List profiles, servers, and endpoints.
- Edit profiles.
- Export profiles.
- Tail logs.
- Open SSH shell.
- Refresh status.
- View generated config paths.

## Operation Layer

The UI must call the same operation layer as external commands.

Required operations:

- `setup(target)`.
- `connect(selector)`.
- `disconnect(selector)`.
- `diagnose(selector)`.
- `refresh_status(selector)`.
- `edit_profile(selector)`.
- `export_profile(selector, mode)`.
- `open_ssh(selector)`.
- `tail_logs(selector)`.

This split keeps UI rendering testable separately from behavior and lets tests use `catbox diagnose` as the stable e2e gate.

## Main Screen

Primary layout:

- Main table: profiles, servers, and endpoints.
- Detail panel: selected target status and metadata.
- Diagnostics panel: latest diagnose summary.
- Action bar: available keyboard actions.
- Operation log: progress and errors from long-running tasks.

Minimum table columns:

- `name`.
- `server`.
- `endpoint`.
- `protocol`.
- `remote`.
- `local`.
- `egress_ip`.
- `google`.
- `delay`.
- `last_checked`.

Status should be visible without opening nested dialogs.

## Actions

Suggested key actions:

- `s`: setup.
- `c`: connect selected endpoint.
- `d`: disconnect selected endpoint.
- `D`: diagnose selected endpoint.
- `r`: refresh status.
- `e`: edit selected profile.
- `x`: export selected profile or endpoint.
- `l`: logs.
- `S`: SSH.
- `?`: help.
- `q`: quit.

Exact keybindings can change during implementation, but actions should stay stable.

## Setup Wizard

The setup wizard should:

1. Collect SSH target details.
2. Detect remote OS, architecture, systemd, existing Xray-core, and port state.
3. Choose or create profile and server aliases.
4. Choose VLESS endpoint settings.
5. Preview remote changes.
6. Execute setup with live output.
7. Run `diagnose` after setup.
8. Show success/failure and next actions.

Setup should be resumable when a partial catbox-managed install exists.

## Diagnose View

The diagnose view should render the same check sequence used by `catbox diagnose`.

Top-level status:

- `ok`.
- `warning`.
- `failed`.

Visible result groups:

- Profile/config validation.
- Local `meow-rs` runtime.
- Remote Xray-core service.
- Routed egress IP.
- Google connectivity.
- Recent errors and suggested action.

## Manual Operations

Manual operations are first-class:

- Open SSH shell for the selected server.
- Show exact remote status commands.
- Tail systemd logs for `catbox-xray`.
- Show generated Xray config path.
- Show generated local `meow-rs` config path.

Destructive actions must show a confirmation and name the exact server/profile affected.

## Editing

Edit should open `$EDITOR` for the selected profile file.

After the editor exits:

- Re-read the profile.
- Validate schema.
- Regenerate derived configs if needed.
- Offer to run diagnose.

## Export

Export is UI-first.

Modes:

- Directly usable export by default, including the endpoint secrets required to connect.
- Redacted export only when the user explicitly chooses review/support mode.

The UI should warn that directly usable exports are sensitive and write them with owner-only permissions. It should also show whether the exported file can be imported as a working connection or is review-only.

## Testability

UI rendering tests should not need real SSH or network access.

Behavior tests should target the operation layer and `catbox diagnose`.

E2E tests should prefer:

```sh
catbox setup <target>
catbox connect <selector>
catbox diagnose <selector>
catbox disconnect <selector>
```

The UI can be smoke-tested separately for startup, navigation, and rendering.
