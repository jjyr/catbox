# Interactive Selector Spec

## Goal

Make commands guided when the user omits a target selector, without making `catbox` itself open a full-screen application by default.

Running `catbox` without a command prints help.

## External Command Boundary

The external CLI is intentionally small:

```sh
catbox
catbox setup <ip>
catbox list
catbox start [name-or-ip]
catbox check [name-or-ip]
catbox export [name-or-ip]
catbox uninstall [name-or-ip]
```

## Selector Trigger

These commands open the interactive selector when no selector is provided:

- `catbox start`
- `catbox check`
- `catbox export`
- `catbox uninstall`

The selector must not run for scripted forms where the selector is already present.

## Selector Contents

Rows are sorted by profile name in alphabetical order.

Minimum columns:

- `name`
- `host IP`
- `ping`

`ping` is the latest locally cached latency, refreshed by `catbox list`.

Controls:

```text
↑/↓ select    Enter confirm    Esc/q cancel
```

## Command Behavior

`catbox start [selector]`:

- Resolves or selects a profile endpoint.
- Generates and validates the meow client config.
- Starts embedded `meow-rs` in the foreground.
- Prints the local proxy address.
- Prints the meow Web UI URL at `http://<api-addr>/ui`.
- Stops on Ctrl-C.

`catbox check [selector]`:

- Resolves or selects a profile endpoint.
- Validates profile and generated config.
- Checks the active foreground runtime.
- Checks remote Xray status when SSH metadata is available.
- Checks routed egress IP and Google connectivity.

`catbox export [selector]`:

- Resolves or selects a profile endpoint.
- Generates a directly usable client config.
- Writes the export with owner-only permissions by default.
- Supports stdout output for scripting.

`catbox uninstall [selector]`:

- Resolves or selects a profile endpoint, or accepts an explicit SSH target.
- Removes only catbox-managed remote paths.
- Preserves local profiles by default.

## Testability

Selector rendering tests should not need SSH or network access.

Behavior tests should target the operation layer and `catbox check`.

E2E tests should prefer:

```sh
catbox setup <target>
catbox list
catbox start <selector>
catbox check <selector>
```
