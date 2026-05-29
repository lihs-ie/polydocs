use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "polydocs")]
#[command(about = "Local documentation retrieval for coding agents")]
#[command(
    after_help = "Manual DB backup: sqlite3 ~/.local/share/polydocs/polydocs.db .backup <dest>"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run the MCP server over stdio.
    Serve,
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Serve => polydocs_presentation::mcp::run_stdio().await,
    };

    if let Err(error) = result {
        eprintln!("polydocs command failed: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn serve_subcommand_is_available() {
        let cli = Cli::try_parse_from(["polydocs", "serve"]).expect("serve parses");
        assert!(matches!(cli.command, Command::Serve));
    }

    #[test]
    fn help_mentions_manual_backup_command() {
        let help = Cli::command().render_long_help().to_string();
        assert!(help.contains("sqlite3 ~/.local/share/polydocs/polydocs.db .backup <dest>"));
    }
}
