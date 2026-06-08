use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "catbox")]
#[command(about = "Guided proxy setup and connection manager")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Provision a remote Xray server and save a local profile.
    Setup(SetupArgs),
    /// List saved catbox profiles without network checks.
    List,
    /// Start the embedded meow-rs runtime in the foreground.
    Start(SelectorArgs),
    /// Check the active or selected route.
    Check(CheckArgs),
    /// Export a directly usable client config.
    Export(ExportArgs),
    /// Remove a catbox-managed remote Xray deployment.
    Uninstall(UninstallArgs),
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
pub struct CheckArgs {
    /// Profile, server, endpoint, host, IP, or ID prefix.
    pub selector: Option<String>,

    /// Per-check timeout in seconds.
    #[arg(long, default_value_t = 10)]
    pub timeout: u64,
}

#[derive(Debug, Args, Clone)]
pub struct UninstallArgs {
    /// Profile, server, host, IP, ID prefix, or SSH target: [user@]host[:port].
    pub target: Option<String>,
}

#[derive(Debug, Args, Clone)]
pub struct ExportArgs {
    /// Profile, server, endpoint, host, IP, or ID prefix.
    pub selector: Option<String>,

    /// Print the generated client config to stdout instead of writing a file.
    #[arg(long)]
    pub stdout: bool,
}
