// SPDX-License-Identifier: FSL-1.1-ALv2

mod commands;

use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use commands::{
    backup::BackupCommand,
    config::ConfigCommand,
    events::EventsArgs,
    fleet::FleetCommand,
    generate::{RandomArgs, parse_atomic_value},
    lookup::ValidateArgs,
    profile::ProfileCommand,
    serve::ServeMode,
};
use hoststamp_api as server;
use hoststamp_core::{
    credits, dictionary,
    generator::{self, GenerateOptions},
    notices,
    profile::{self, ProfileSlug},
};
use std::{io, net::SocketAddr, path::PathBuf};
use uuid::Uuid;

#[derive(Parser, Debug)]
#[command(version, about = "Hoststamp CLI, API server, and local UX.")]
struct Cli {
    /// Print license and attribution information.
    #[arg(long, global = true)]
    credits: bool,

    /// Path to the Hoststamp config file.
    #[arg(long, global = true, value_name = "PATH")]
    config: Option<PathBuf>,

    /// Database URL for Hoststamp profiles.
    #[arg(long, global = true, value_name = "URL")]
    database_url: Option<String>,

    /// Profile slug to use for generation defaults.
    #[arg(
        long,
        global = true,
        default_value = profile::DEFAULT_PROFILE_SLUG,
        value_parser = profile::parse_profile_slug
    )]
    profile: ProfileSlug,

    #[command(flatten)]
    generate: GenerateArgs,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Args, Debug, Clone)]
struct GenerateArgs {
    /// Print available category names and counts.
    #[arg(long, global = true)]
    list_categories: bool,

    /// Print capacity for the selected profile configuration.
    #[arg(long, global = true)]
    capacity: bool,

    /// Number of hostnames to generate.
    #[arg(long, global = true, value_parser = generator::parse_count)]
    count: Option<usize>,

    /// Print generated hostnames as JSON with metadata.
    #[arg(long, global = true)]
    json: bool,
}

impl GenerateArgs {
    fn has_unsupported_regenerate_options(&self) -> bool {
        self.capacity
    }

    fn has_capacity_or_count_options(&self) -> bool {
        self.capacity || self.count.is_some()
    }

    fn options(&self, base: GenerateOptions) -> GenerateOptions {
        GenerateOptions {
            count: self.count.unwrap_or(base.count),
            ..base
        }
    }
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Generate hostnames.
    Generate,
    /// Generate stateless random hostnames.
    Random(RandomArgs),
    /// Regenerate a profile-backed hostname from an atomic value.
    Regenerate {
        /// Immutable profile UUID to regenerate from instead of the active --profile slug.
        #[arg(long, value_name = "UUID")]
        profile_id: Option<Uuid>,
        /// Atomic value to regenerate.
        #[arg(long, value_parser = parse_atomic_value)]
        atomic_value: i64,
    },
    /// Look up a profile-backed hostname.
    Lookup {
        /// Hostname to validate.
        hostname: String,
    },
    /// Validate profile-backed hostnames for CI and bulk checks.
    Validate(ValidateArgs),
    /// Audit existing hostname inventories against a Hoststamp profile.
    Fleet {
        #[command(subcommand)]
        command: FleetCommand,
    },
    /// Inspect or manage Hoststamp configuration.
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Inspect or manage Hoststamp profiles.
    Profile {
        #[command(subcommand)]
        command: ProfileCommand,
    },
    /// Inspect audit events.
    Events(EventsArgs),
    /// Export Hoststamp backup bundles.
    Backup {
        #[command(subcommand)]
        command: BackupCommand,
    },
    /// Print a shell completion script.
    Completions {
        /// Shell to generate completions for.
        #[arg(value_enum)]
        shell: CompletionShell,
    },
    /// Print the generated man page.
    Man,
    /// Print the OpenAPI document.
    Openapi {
        /// Output format for the OpenAPI document.
        #[arg(long, value_enum, default_value_t = OpenapiFormat::Json)]
        format: OpenapiFormat,
    },
    /// Run the API server and local UX.
    Serve {
        /// Address the server should bind to.
        #[arg(long)]
        addr: Option<SocketAddr>,

        /// Server surfaces to expose.
        #[arg(long, value_enum, default_value_t = ServeMode::All)]
        mode: ServeMode,
    },
    /// Print generated third-party notices.
    #[command(hide = true)]
    Notices,
    /// Print the category table for docs/dictionaries.md.
    #[command(hide = true)]
    CategoryTable,
    /// Print a local health payload.
    Health,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CompletionShell {
    Bash,
    Zsh,
    Fish,
}

impl From<CompletionShell> for clap_complete::Shell {
    fn from(shell: CompletionShell) -> Self {
        match shell {
            CompletionShell::Bash => Self::Bash,
            CompletionShell::Zsh => Self::Zsh,
            CompletionShell::Fish => Self::Fish,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum OpenapiFormat {
    Json,
    Yaml,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut cli = Cli::parse();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    if cli.credits {
        println!("{}", credits::text());
        return Ok(());
    }

    if cli.generate.list_categories {
        for category in dictionary::category_names() {
            let count = dictionary::total_words(category).unwrap_or(0);
            println!("{category}\t{count}");
        }
        return Ok(());
    }

    let command = cli.command.take().unwrap_or(Command::Generate);

    match command {
        Command::Health => {
            println!("{}", serde_json::to_string(&server::health_payload())?);
            Ok(())
        }
        Command::Notices => {
            print!("{}", notices::text());
            Ok(())
        }
        Command::CategoryTable => {
            print!("{}", dictionary::category_table());
            Ok(())
        }
        Command::Completions { shell } => {
            let mut command = Cli::command();
            let bin_name = command.get_name().to_owned();
            let shell: clap_complete::Shell = shell.into();
            clap_complete::generate(shell, &mut command, bin_name, &mut io::stdout());
            Ok(())
        }
        Command::Man => {
            clap_mangen::Man::new(Cli::command()).render(&mut io::stdout())?;
            Ok(())
        }
        Command::Openapi { format } => {
            match format {
                OpenapiFormat::Json => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(server::openapi_document())?
                    );
                }
                OpenapiFormat::Yaml => {
                    print!("{}", server::openapi_document_yaml());
                }
            }
            Ok(())
        }
        Command::Config { command } => commands::config::run(&cli, command),
        Command::Profile { command } => commands::profile::run(&cli, command),
        Command::Events(args) => commands::events::run(&cli, args),
        Command::Fleet { command } => commands::fleet::run(&cli, command),
        Command::Backup { command } => commands::backup::run(&cli, command),
        Command::Generate => commands::generate::generate(&cli),
        Command::Random(args) => commands::generate::random(&cli, args),
        Command::Regenerate {
            profile_id,
            atomic_value,
        } => commands::generate::regenerate(&cli, profile_id, atomic_value),
        Command::Lookup { hostname } => commands::lookup::lookup(&cli, hostname),
        Command::Validate(args) => commands::lookup::validate(&cli, args),
        Command::Serve { addr, mode } => commands::serve::run(&cli, addr, mode).await,
    }
}
