use anyhow::Result;
use catbox::cli::{Cli, Commands};
use catbox::{daemon, diagnose, ops, ui};
use clap::Parser;

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Some(Commands::Setup(args)) => ops::setup(args).await,
        Some(Commands::Connect(args)) => ops::connect(args).await,
        Some(Commands::Disconnect(args)) => ops::disconnect(args).await,
        Some(Commands::Diagnose(args)) => diagnose::run(args).await,
        Some(Commands::Daemon) => daemon::run_foreground().await,
        None => ui::run().await,
    }
}
