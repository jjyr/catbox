# Diagnose Spec

## Goal

`catbox diagnose [name-or-ip]` verifies whether the active or selected route is usable and whether traffic exits through an expected IP.

It is both:

- A user-facing troubleshooting command.
- The primary scripted verification command for tests.

## References

- ipify public IP API: https://www.ipify.org/
- ifconfig.co public IP endpoint: https://ifconfig.co/
- Google/gstatic 204 connectivity endpoint: https://www.gstatic.com/generate_204

## Command Shape

```sh
catbox diagnose [name-or-ip]
catbox diagnose [name-or-ip] --timeout 10
```

Selector behavior:

- No selector: diagnose the active connection.
- Selector provided: resolve profile, server, endpoint, host, IP, or ID prefix.

## Check Phases

### 1. Profile Validation

Checks:

- Profile exists.
- Schema version is supported.
- Selected server and endpoint exist.
- Required secrets are present.
- VLESS UUID and TLS settings are present for client-side checks.
- Generated config paths are writable/readable as needed.

Failure here means local state is invalid.

### 2. Generated Config Validation

Checks:

- Generated `meow-rs` YAML exists or can be regenerated.
- Embedded `meow_config::load_config` accepts the generated client YAML.
- Generated Xray JSON exists for catbox-managed servers.
- Xray JSON parses locally as JSON.

If remote Xray supports config testing and SSH is available, also run the remote Xray config test.

### 3. Local Runtime

Checks:

- Catbox-owned local `meow-rs` runtime is running when expected.
- Local `meow-rs` API responds to `GET /version`.
- Selected proxy appears in `GET /proxies`.
- Local listener port is reachable.

### 4. Remote Runtime

Checks when SSH metadata is available:

- SSH connection succeeds.
- Catbox marker exists.
- Xray-core binary exists and reports version.
- `systemctl is-active catbox-xray` reports active.
- Configured VLESS port is listening.

Remote failures should include the command that failed and the stderr summary.

### 5. Egress IP

Diagnose should query multiple public IP endpoints directly and through the selected route.

Default endpoint candidates:

- `https://api.ipify.org?format=json`
- `https://api64.ipify.org?format=json`
- `https://ifconfig.co/json`

The routed request must go through the local `meow-rs` listener.

The result should include:

- `direct_ip`.
- `routed_ip`.
- `endpoint_used`.
- `ip_changed`: whether routed IP differs from direct IP.
- `ip_qualified`: whether routed IP matches the profile's expected egress policy.

Default egress policy:

- If `expected_egress_ip` is configured, require exact match.
- Else if `expected_egress_cidr` is configured, require membership.
- Else default to warning-only comparison against the server host/IP.

Reasoning:

- Some servers may egress through NAT or provider-specific addresses, so strict equality with the SSH host must not be the only possible success policy.

### 6. Google Connectivity

Diagnose should test Google reachability through the selected route.

Default checks:

- `https://www.google.com/generate_204`
- fallback: `https://www.gstatic.com/generate_204`
- fallback: `https://www.google.com/`

Success:

- HTTP 204 for `generate_204`, or any 2xx/3xx response for the fallback page check.

Failure should clearly distinguish:

- DNS failure.
- TCP connect failure.
- TLS failure.
- HTTP timeout.
- Non-success status.

### 7. Optional Delay Probe

When local `meow-rs` API is available, call:

```text
GET /proxies/{name}/delay?url=https://www.google.com/generate_204&timeout=<ms>
```

This is advisory and should not replace the routed HTTP checks above.

## Human Output

Human output should be line-oriented. Each phase prints a start line, then a status marker and short result:

```text
Checking profile...
✅ Profile: profile valid
Checking generated config...
✅ Generated config: embedded meow config validates
Checking local runtime...
✅ Local runtime: meow API reachable
Checking remote Xray...
✅ Remote Xray: remote catbox-xray active
Checking egress IP...
✅ Egress IP: direct via https://api.ipify.org?format=json; routed IP differs; routed_ip=203.0.113.10
Checking Google connectivity...
✅ Google: google reachable; http_status=204
Conclusion: ✅ OK - route is usable.
```

On failure, mark the failed check and end with a short failed conclusion:

```text
Checking profile...
❌ Profile: no profiles found under /Users/example/.catbox/profiles
Conclusion: ❌ FAILED - route is not usable.
```

Status values:

- `ok`.
- `warning`.
- `failed`.
- `skipped`.

Top-level result:

- `ok`: required checks passed.
- `warning`: required checks passed but advisory checks failed.
- `failed`: one or more required checks failed.

## Exit Codes

- `0`: result is `ok` or `warning`.
- `1`: result is `failed`.
- `2`: invalid command arguments or ambiguous selector.
- `3`: internal error or unexpected diagnostic failure.

Tests that require strict success should assert exit code `0`, the final `Conclusion: ✅ OK` marker, and key per-check markers.

## Test Strategy

Use `diagnose` as the main e2e gate.

Recommended test assertions:

- Output contains `✅ Profile`.
- Output contains `✅ Local runtime`.
- Output contains `✅ Remote Xray` for tests with SSH access.
- Output contains `✅ Egress IP` and a routed IP when direct and routed paths are expected to differ.
- Output contains `✅ Google`.
- Output ends with `Conclusion: ✅ OK`.

Unit tests should cover:

- Selector resolution.
- Line-oriented output mapping.
- Egress policy evaluation.
- Mapping check results to top-level result and exit code.

Integration tests should be able to inject mock HTTP endpoints for IP and Google checks so most tests do not depend on public internet availability.
