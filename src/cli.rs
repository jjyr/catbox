use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "catbox")]
#[command(about = "Interactive proxy setup and connection manager")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Provision a remote Xray server and save a local profile.
    Setup(SetupArgs),
    /// Start the embedded meow-rs runtime for a saved profile.
    Connect(SelectorArgs),
    /// Stop the catbox-owned embedded runtime.
    Disconnect(SelectorArgs),
    /// Diagnose the active or selected route.
    Diagnose(DiagnoseArgs),
    /// Run the catbox embedded-runtime daemon.
    #[command(hide = true)]
    Daemon,
}

#[derive(Debug, Args, Clone)]
pub struct SetupArgs {
    /// SSH target: [user@]host[:port].
    pub target: String,

    /// Profile/server alias. Defaults to a generated short name.
    #[arg(long)]
    pub name: Option<String>,

    /// Remote VLESS listen port.
    #[arg(long, default_value_t = 443)]
    pub vless_port: u16,

    /// Local mixed HTTP/SOCKS listener port for meow.
    #[arg(long, default_value_t = 17890)]
    pub mixed_port: u16,

    /// Local meow API port.
    #[arg(long, default_value_t = 19090)]
    pub api_port: u16,

    /// Only generate profile and configs; do not run SSH installation.
    #[arg(long)]
    pub dry_run: bool,

    /// Xray release tag override. Default uses newest GitHub release entry.
    #[arg(long)]
    pub xray_tag: Option<String>,
}

#[derive(Debug, Args, Clone)]
pub struct SelectorArgs {
    /// Profile, server, endpoint, host, IP, or ID prefix.
    pub selector: Option<String>,
}

#[derive(Debug, Args, Clone)]
pub struct DiagnoseArgs {
    /// Profile, server, endpoint, host, IP, or ID prefix.
    pub selector: Option<String>,

    /// Per-check timeout in seconds.
    #[arg(long, default_value_t = 10)]
    pub timeout: u64,
}
