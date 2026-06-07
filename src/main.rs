use anyhow::Result;
use catbox::cli::{Cli, Commands};
use catbox::ops;
use clap::{CommandFactory, Parser};

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Some(Commands::Setup(args)) => ops::setup(args).await,
        Some(Commands::List) => ops::list().await,
        Some(Commands::Start(args)) => ops::start(args).await,
        Some(Commands::Check(args)) => ops::check(args).await,
        Some(Commands::Export(args)) => ops::export(args).await,
        Some(Commands::Uninstall(args)) => ops::uninstall(args).await,
        None => {
            Cli::command().print_help()?;
            println!();
            Ok(())
        }
    }
}
