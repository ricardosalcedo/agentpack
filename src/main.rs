mod commands;
mod manifest;
mod mcp_registry;
mod npm;
mod registry;
mod resolver;

#[cfg(test)]
mod tests;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "agentpack",
    version,
    about = "Dependency manager for MCP servers and AI agents"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Initialize a new agentpack.json
    Init,
    /// Add a dependency
    Add {
        /// Package (e.g. io.github.anthropic/filesystem@^1.2.0)
        package: String,
        /// Add as agent dependency
        #[arg(long)]
        agent: bool,
        /// Extra arguments for the server, e.g. a directory it may use
        #[arg(last = true)]
        args: Vec<String>,
    },
    /// Resolve dependencies and generate lock file
    Install {
        /// Only resolve deps in this profile
        #[arg(long)]
        profile: Option<String>,
        /// Fail if the lock file is out of date or doesn't match npm (for CI)
        #[arg(long)]
        frozen: bool,
    },
    /// Display the dependency graph
    Graph,
    /// Export config for a target client
    Export {
        /// Target: claude-desktop, vscode, kiro, kiro-global, cursor, gateway
        #[arg(long)]
        target: String,
        /// Export only deps in this profile
        #[arg(long)]
        profile: Option<String>,
        /// Merge into existing config instead of overwriting
        #[arg(long)]
        merge: bool,
        /// Replace an existing config, dropping settings AgentPack didn't write
        #[arg(long, conflicts_with = "merge")]
        force: bool,
    },
    /// Start all dependency servers/agents in order
    Run,
    /// Check for security and configuration issues
    Audit,
    /// Save a package's manifest in packages/, from the MCP registry or a URL
    Fetch {
        /// Package name, with an optional version (name@^1.2.0)
        name: String,
        /// Fetch from here instead (https://, github:owner/repo, or file://)
        #[arg(long)]
        source: Option<String>,
        /// Extra arguments for the server
        #[arg(last = true)]
        args: Vec<String>,
    },
    /// Validate agent capability requirements
    Validate,
    /// Import an existing MCP server by introspecting its tools
    Import {
        /// Package name (e.g. io.github.stripe/payments)
        #[arg(long)]
        name: String,
        /// Command to start the server (followed by its args after --)
        #[arg(long)]
        command: String,
        /// Arguments for the command
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Move packages to the newest versions your constraints allow
    Update,
    /// Check environment and project health
    Doctor,
    /// Search the MCP registry, verified servers first
    Search {
        /// Search query (name, capability, tool name)
        query: String,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Init => commands::init::run(),
        Commands::Add {
            package,
            agent,
            args,
        } => commands::add::run(&package, agent, &args),
        Commands::Install { profile, frozen } => commands::install::run(profile.as_deref(), frozen),
        Commands::Graph => commands::graph::run(),
        Commands::Export {
            target,
            profile,
            merge,
            force,
        } => commands::export::run(&target, profile.as_deref(), merge, force),
        Commands::Run => commands::run::run(),
        Commands::Audit => commands::audit::run(),
        Commands::Fetch { name, source, args } => {
            commands::fetch::run(&name, source.as_deref(), &args)
        }
        Commands::Validate => commands::validate::run(),
        Commands::Import {
            name,
            command,
            args,
        } => commands::import::run(&name, &command, &args),
        Commands::Update => commands::update::run(),
        Commands::Doctor => commands::doctor::run(),
        Commands::Search { query } => commands::search::run(&query),
    }
}
