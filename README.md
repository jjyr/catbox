# catbox

catbox is a guided CLI/TUI tool for setting up and using a tunnel from your local machine to a remote server.

The goal is to make tunnel setup and daily use simple: provision a remote server, keep a local profile, start the local tunnel, check whether it works, and export the client config when needed.

## Usage

Open the interactive dashboard:

```sh
catbox
```

Set up a remote server:

```sh
catbox setup <ip>
```

List local profiles:

```sh
catbox list
```

Start a tunnel:

```sh
catbox start [name-or-ip]
```

Check a tunnel:

```sh
catbox check [name-or-ip]
```

Export a client config:

```sh
catbox export [name-or-ip]
```

Uninstall a managed remote setup:

```sh
catbox uninstall [name-or-ip]
```

## Commands

- `catbox`: open the interactive dashboard.
- `catbox setup <ip>`: provision a remote server and save a local profile.
- `catbox list`: print saved local profiles.
- `catbox start [name-or-ip]`: start the local tunnel.
- `catbox check [name-or-ip]`: diagnose whether the tunnel is usable.
- `catbox export [name-or-ip]`: export a usable client config.
- `catbox uninstall [name-or-ip]`: remove a managed remote setup and its local profile.
