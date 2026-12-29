use clap::{Parser, Subcommand};
use serde_json::{Value, json};
use siq::pack_ops::{self, CliError, SCHEMA_VERSION};
use std::{path::PathBuf, process::ExitCode};
mod workspace_client;

// Release builds opt in to a date/hash stamp without changing Cargo semver
// or the versioned JSON protocol. Unstamped development builds retain semver.
const CLI_VERSION: &str = match option_env!("SIQ_PACK_RELEASE_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

#[derive(Parser)]
#[command(
    name = "siq-pack",
    version = CLI_VERSION,
    about = "Local, agent-friendly SIQ discovery and safe composition.",
    long_about = "Discover and compose local SIGame .siq packs. The default output is pretty JSON; --json makes it compact. Archive commands never modify input files. Opt-in workspace commands use a trusted local editor API; workspace apply defaults to dry-run. Use agent-help and schema for the agent workflow."
)]
struct Cli {
    /// Emit compact JSON; diagnostic errors are JSON on stderr.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Commands,
}
#[derive(Subcommand)]
enum Commands {
    /// Inspect a local pack without exposing answers or question text by default.
    Inspect {
        pack: PathBuf,
        /// Include question text, type and price.
        #[arg(long)]
        questions: bool,
        /// Explicitly include right/wrong answers (implies --questions).
        #[arg(long)]
        answers: bool,
    },
    /// List local .siq files in one directory; match metadata, rounds and themes.
    Catalog {
        directory: PathBuf,
        /// Case-insensitive substring in names, descriptions and metadata.
        #[arg(long)]
        query: Option<String>,
        /// Maximum number of files to scan, in lexical order (1–500).
        #[arg(long, default_value_t = 200)]
        limit: usize,
    },
    /// Validate bounded archive, internal references and media CRC/SHA-256.
    Validate { pack: PathBuf },
    /// Inspect a versioned composition plan without writing an output file.
    Plan { plan: PathBuf },
    /// Compose a new .siq from a plan, or perform a read-only dry run.
    Compose {
        #[arg(long)]
        plan: PathBuf,
        /// Explicit new .siq path; refuses to overwrite an existing file.
        #[arg(long, required_unless_present = "dry_run", conflicts_with = "dry_run")]
        output: Option<PathBuf>,
        /// Validate inputs/selections and predict counts without writing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Connect to a trusted local editor workspace (explicit opt-in).
    #[command(visible_alias = "ws")]
    Workspace(Box<workspace_client::WorkspaceArgs>),
    /// Print JSON Schema for the versioned composition plan.
    Schema,
    /// Print concise tested instructions for an AI agent.
    AgentHelp,
}
const AGENT_HELP: &str = include_str!("../../../docs/siq-pack-agent.md");
const PLAN_SCHEMA: &str = include_str!("../../../docs/siq-pack-plan.schema.json");
fn run(command: Commands) -> Result<Value, CliError> {
    match command {
        Commands::Inspect {
            pack,
            questions,
            answers,
        } => pack_ops::inspect(&pack, questions, answers),
        Commands::Catalog {
            directory,
            query,
            limit,
        } => pack_ops::catalog(&directory, query.as_deref(), limit),
        Commands::Validate { pack } => pack_ops::validate(&pack),
        Commands::Plan { plan } => {
            let prepared = pack_ops::prepare(&plan)?;
            Ok(prepared.summary().clone())
        }
        Commands::Compose {
            plan,
            output,
            dry_run,
        } => {
            let prepared = pack_ops::prepare(&plan)?;
            if dry_run {
                Ok(prepared.summary().clone())
            } else {
                pack_ops::apply(
                    prepared,
                    &output.ok_or(CliError {
                        code: "invalid_plan",
                        message: "--output is required".into(),
                    })?,
                )
            }
        }
        Commands::Workspace(_) => unreachable!("workspace handled separately"),
        Commands::Schema => serde_json::from_str(PLAN_SCHEMA).map_err(|e| CliError {
            code: "schema",
            message: e.to_string(),
        }),
        Commands::AgentHelp => {
            Ok(json!({"schema_version":SCHEMA_VERSION,"ok":true,"guide":AGENT_HELP}))
        }
    }
}
fn main() -> ExitCode {
    let cli = Cli::parse();
    if matches!(&cli.command, Commands::AgentHelp) && !cli.json {
        print!("{AGENT_HELP}");
        return ExitCode::SUCCESS;
    }
    match cli.command {
        Commands::Workspace(args) => emit(workspace_client::run(*args), cli.json),
        command => emit(run(command), cli.json),
    }
}
fn emit<E: serde::Serialize>(result: Result<Value, E>, compact: bool) -> ExitCode {
    match result {
        Ok(value) => {
            if compact {
                println!("{value}");
            } else {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).expect("serializable JSON")
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!(
                "{}",
                json!({"schema_version":SCHEMA_VERSION,"ok":false,"error":error})
            );
            ExitCode::FAILURE
        }
    }
}
