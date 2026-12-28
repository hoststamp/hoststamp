// SPDX-License-Identifier: FSL-1.1-ALv2

use super::{
    events::record_profile_event,
    load_profile_store,
    output::{hex_string, print_lengths, print_profile_show, print_string_array},
};
use crate::Cli;
use anyhow::Context;
use clap::{Args, Subcommand};
use hoststamp_core::{
    config,
    generator::{self, GenerateOptions},
    profile::ProfileConfig,
    storage::{self, StoredProfile},
};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Subcommand, Debug)]
pub(crate) enum ConfigCommand {
    /// Create a bootstrap config file without overwriting an existing file.
    Init,
    /// Print the resolved bootstrap and profile configuration.
    Show,
    /// Persist selected generator settings on the active profile.
    Set(ConfigSetArgs),
}

#[derive(Args, Debug, Clone)]
pub(crate) struct ConfigSetArgs {
    /// Enable or disable the first word position.
    #[arg(long)]
    word1_enabled: Option<bool>,

    /// Allowed lengths for the first word (comma list or "any").
    #[arg(long, value_name = "LENGTHS")]
    word1_lengths: Option<String>,

    /// Comma-separated categories for the first word position.
    #[arg(long, value_name = "CATEGORIES")]
    word1_categories: Option<String>,

    /// Enable or disable the second word position.
    #[arg(long)]
    word2_enabled: Option<bool>,

    /// Allowed lengths for the second word (comma list or "any").
    #[arg(long, value_name = "LENGTHS")]
    word2_lengths: Option<String>,

    /// Comma-separated categories for the second word position.
    #[arg(long, value_name = "CATEGORIES")]
    word2_categories: Option<String>,

    /// Enable or disable the suffix segment.
    #[arg(long)]
    suffix_enabled: Option<bool>,

    /// Minimum number of lowercase alphanumeric characters in the suffix.
    #[arg(long, value_parser = generator::parse_suffix_min_length)]
    suffix_min_length: Option<usize>,
}

impl ConfigSetArgs {
    fn is_empty(&self) -> bool {
        self.word1_enabled.is_none()
            && self.word1_lengths.is_none()
            && self.word1_categories.is_none()
            && self.word2_enabled.is_none()
            && self.word2_lengths.is_none()
            && self.word2_categories.is_none()
            && self.suffix_enabled.is_none()
            && self.suffix_min_length.is_none()
    }

    pub(crate) fn apply(&self, config: ProfileConfig) -> anyhow::Result<ProfileConfig> {
        let mut options = config.to_generate_options(generator::DEFAULT_COUNT);
        if let Some(enabled) = self.word1_enabled {
            options.word1_enabled = enabled;
        }
        if let Some(value) = self.word1_lengths.as_deref() {
            options.word1_lengths = generator::parse_lengths(value).map_err(anyhow::Error::msg)?;
        }
        if let Some(value) = self.word1_categories.as_deref() {
            options.word1_categories =
                generator::parse_categories(value).map_err(anyhow::Error::msg)?;
        }
        if let Some(enabled) = self.word2_enabled {
            options.word2_enabled = enabled;
        }
        if let Some(value) = self.word2_lengths.as_deref() {
            options.word2_lengths = generator::parse_lengths(value).map_err(anyhow::Error::msg)?;
        }
        if let Some(value) = self.word2_categories.as_deref() {
            options.word2_categories =
                generator::parse_categories(value).map_err(anyhow::Error::msg)?;
        }
        if let Some(enabled) = self.suffix_enabled {
            options.suffix_enabled = enabled;
        }
        if let Some(min_length) = self.suffix_min_length {
            options.suffix_min_length = min_length;
        }
        ProfileConfig::try_from_options(&options)
    }
}

pub(crate) fn run(cli: &Cli, command: ConfigCommand) -> anyhow::Result<()> {
    match command {
        ConfigCommand::Init => {
            let path = resolve_config_init_path(cli.config.clone())?;
            write_initial_config(&path)?;
            println!("created config file {}", path.display());
            Ok(())
        }
        ConfigCommand::Show => {
            let (settings, mut store) =
                load_profile_store(cli.config.clone(), cli.database_url.clone())?;
            let profile = store.load_or_seed_profile(&cli.profile, &ProfileConfig::default())?;
            let base = profile.config.to_generate_options(generator::DEFAULT_COUNT);
            let options = cli.generate.options(base);
            print_config_show(&settings, &profile, &options);
            Ok(())
        }
        ConfigCommand::Set(args) => {
            let (_settings, mut store) =
                load_profile_store(cli.config.clone(), cli.database_url.clone())?;
            if args.is_empty() {
                anyhow::bail!("config set requires at least one setting");
            }
            let profile = store.load_or_seed_profile(&cli.profile, &ProfileConfig::default())?;
            let desired_config = args.apply(profile.config.clone())?;
            let options = desired_config.to_generate_options(generator::DEFAULT_COUNT);
            generator::validate_generate_options(&options)?;
            if desired_config == profile.config {
                print_profile_show(&profile);
                return Ok(());
            }
            confirm_profile_config_replacement(&profile, &desired_config)?;
            let slug = profile.slug.clone();
            let previous_profile = profile;
            let profile = store.replace_profile_config(&slug, &desired_config)?;
            record_profile_event(
                &mut store,
                "profile.config.replace",
                &profile,
                serde_json::json!({
                    "previous_profile_id": previous_profile.id.to_string(),
                    "previous_config_hash": hex_string(&previous_profile.config_hash),
                    "config_hash": hex_string(&profile.config_hash),
                }),
            );
            print_profile_show(&profile);
            Ok(())
        }
    }
}

const INITIAL_CONFIG_TEMPLATE: &str = r#"# Hoststamp bootstrap configuration.
#
# Generator profile settings live in the Hoststamp profile database. This file
# only controls bootstrap settings: server bind address, storage location, and
# API authentication.
#
# Generate 32-character secret values with OpenSSL:
#
#   openssl rand -base64 24
#
# Keep these values in your shell, service manager, container secret store, or
# another secret manager. Do not commit them to source control.

[server]
# addr = "127.0.0.1:8080"

[storage]
# Defaults to hoststamp.db next to this config file.
# url = "sqlite:///home/hoststamp/.config/hoststamp/hoststamp.db"

[api.auth]
# Disabled by default for local development. Set to true before exposing the
# API beyond a trusted local environment.
required = false

# For local single-user setups, uncomment and set direct secret values here.
# For shared systems, keep secrets in environment variables or a secret manager.
# If secrets are stored here, keep this file private with chmod 600.
# admin_token = "replace-with-openssl-output"
# token_hash_key = "replace-with-openssl-output"

# Environment variables override direct secret values when both are present.
admin_token_env = "HOSTSTAMP_ADMIN_TOKEN"
token_hash_key_env = "HOSTSTAMP_TOKEN_HASH_KEY"

# Example:
#   export HOSTSTAMP_ADMIN_TOKEN="$(openssl rand -base64 24)"
#   export HOSTSTAMP_TOKEN_HASH_KEY="$(openssl rand -base64 24)"
"#;

fn resolve_config_init_path(config_arg: Option<PathBuf>) -> anyhow::Result<PathBuf> {
    if let Some(path) = config_arg {
        return Ok(path);
    }
    if let Some(path) = std::env::var_os(config::CONFIG_ENV) {
        return Ok(PathBuf::from(path));
    }
    config::default_user_config_path().ok_or_else(|| {
        anyhow::anyhow!(
            "cannot determine default config path; pass --config or set {}",
            config::CONFIG_ENV
        )
    })
}

fn write_initial_config(path: &Path) -> anyhow::Result<()> {
    if path.exists() {
        anyhow::bail!(
            "config file already exists: {}; refusing to overwrite",
            path.display()
        );
    }

    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create config directory {}", parent.display()))?;
    }

    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options
        .open(path)
        .with_context(|| format!("failed to create config file {}", path.display()))?;
    file.write_all(INITIAL_CONFIG_TEMPLATE.as_bytes())
        .with_context(|| format!("failed to write config file {}", path.display()))?;
    Ok(())
}

fn print_config_show(
    settings: &config::Settings,
    profile: &StoredProfile,
    options: &GenerateOptions,
) {
    println!("[bootstrap]");
    println!("server_addr = {:?}", settings.addr.to_string());
    println!(
        "config_path = {:?}",
        settings
            .config_path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "not loaded".to_owned())
    );
    println!(
        "database_url = {:?}",
        format_storage_url(&settings.database_url)
    );
    println!();
    println!("[api.auth]");
    println!("required = {}", settings.auth.required);
    println!(
        "admin_token_configured = {}",
        settings.auth.admin_token.is_some()
    );
    println!(
        "token_hash_key_configured = {}",
        settings.auth.token_hash_key.is_some()
    );
    println!();

    print_profile_show(profile);
    println!();
    print_generate_options("effective.generate", options);
}

fn print_generate_options(prefix: &str, options: &GenerateOptions) {
    println!("[{prefix}]");
    println!("engine = {:?}", options.engine.to_string());
    println!("dictionary_version = {}", options.dictionary_version);
    println!("blocklist_version = {}", options.blocklist_version);
    println!();

    println!("[{prefix}.word1]");
    println!("enabled = {}", options.word1_enabled);
    print_lengths("lengths", options.word1_lengths.as_deref());
    print_string_array("categories", &options.word1_categories);
    println!();

    println!("[{prefix}.word2]");
    println!("enabled = {}", options.word2_enabled);
    print_lengths("lengths", options.word2_lengths.as_deref());
    print_string_array("categories", &options.word2_categories);
    println!();

    println!("[{prefix}.suffix]");
    println!("enabled = {}", options.suffix_enabled);
    println!("min_length = {}", options.suffix_min_length);
    println!();

    println!("[{prefix}.request]");
    println!("count = {}", options.count);
}

fn format_storage_url(url: &storage::StorageUrl) -> String {
    match url {
        storage::StorageUrl::Sqlite(path) => format!("sqlite://{}", path.display()),
        storage::StorageUrl::Postgres(_) => "postgres://<redacted>".to_owned(),
    }
}

fn confirm_profile_config_replacement(
    profile: &StoredProfile,
    desired_config: &ProfileConfig,
) -> anyhow::Result<()> {
    let mut stderr = io::stderr();
    writeln!(
        stderr,
        "Atomic generation requires a stable profile configuration."
    )?;
    writeln!(
        stderr,
        "Profile {:?} differs from the requested profile configuration.",
        profile.slug.as_str()
    )?;
    writeln!(
        stderr,
        "Replacing it will create a new profile UUID, reset the atomic counter, and invalidate existing profile tokens."
    )?;
    print_profile_config_replacement_preview(&mut stderr, profile, desired_config)?;
    write!(
        stderr,
        "Type the profile slug ({}) to continue: ",
        profile.slug.as_str()
    )?;
    stderr.flush()?;

    let mut first = String::new();
    if io::stdin().read_line(&mut first)? == 0 {
        anyhow::bail!(
            "profile replacement requires interactive confirmation; re-run interactively or use matching profile config settings"
        );
    }
    if first.trim() != profile.slug.as_str() {
        anyhow::bail!("profile replacement cancelled");
    }

    write!(stderr, "Type replace to confirm profile replacement: ")?;
    stderr.flush()?;

    let mut second = String::new();
    if io::stdin().read_line(&mut second)? == 0 {
        anyhow::bail!(
            "profile replacement requires interactive confirmation; re-run interactively or use matching profile config settings"
        );
    }
    if !second.trim().eq_ignore_ascii_case("replace") {
        anyhow::bail!("profile replacement cancelled");
    }

    Ok(())
}

fn print_profile_config_replacement_preview(
    writer: &mut impl Write,
    profile: &StoredProfile,
    desired_config: &ProfileConfig,
) -> anyhow::Result<()> {
    let desired_hash = storage::config_hash(desired_config)?;
    writeln!(writer)?;
    writeln!(writer, "[profile.config.replacement]")?;
    writeln!(writer, "slug = {:?}", profile.slug.as_str())?;
    writeln!(writer, "current_profile_id = {:?}", profile.id.to_string())?;
    writeln!(writer, "replacement_profile_id = \"new\"")?;
    writeln!(
        writer,
        "current_last_atomic_value = {}",
        profile.last_atomic_value
    )?;
    writeln!(writer, "replacement_last_atomic_value = 0")?;
    writeln!(
        writer,
        "current_config_hash = {:?}",
        hex_string(&profile.config_hash)
    )?;
    writeln!(
        writer,
        "replacement_config_hash = {:?}",
        hex_string(&desired_hash)
    )?;
    writeln!(writer, "existing_profile_tokens = \"invalidated\"")?;
    writeln!(writer)?;
    writeln!(writer, "[profile.config.diff]")?;
    writeln!(writer, "field\tcurrent\treplacement")?;
    for row in profile_config_diff_rows(&profile.config, desired_config)? {
        writeln!(
            writer,
            "{}\t{}\t{}",
            row.field, row.current, row.replacement
        )?;
    }
    writeln!(writer)?;
    Ok(())
}

struct ProfileConfigDiffRow {
    field: String,
    current: String,
    replacement: String,
}

fn profile_config_diff_rows(
    current: &ProfileConfig,
    replacement: &ProfileConfig,
) -> anyhow::Result<Vec<ProfileConfigDiffRow>> {
    let current = serde_json::to_value(current)?;
    let replacement = serde_json::to_value(replacement)?;
    let mut rows = Vec::new();
    push_json_diff_rows(&mut rows, "", current, replacement);
    Ok(rows)
}

fn push_json_diff_rows(
    rows: &mut Vec<ProfileConfigDiffRow>,
    prefix: &str,
    current: serde_json::Value,
    replacement: serde_json::Value,
) {
    if current == replacement {
        return;
    }

    match (current, replacement) {
        (serde_json::Value::Object(current), serde_json::Value::Object(replacement)) => {
            let mut keys = std::collections::BTreeSet::new();
            keys.extend(current.keys().cloned());
            keys.extend(replacement.keys().cloned());
            for key in keys {
                let field = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                push_json_diff_rows(
                    rows,
                    &field,
                    current
                        .get(&key)
                        .cloned()
                        .unwrap_or(serde_json::Value::Null),
                    replacement
                        .get(&key)
                        .cloned()
                        .unwrap_or(serde_json::Value::Null),
                );
            }
        }
        (current, replacement) => {
            if is_hidden_profile_config_diff_field(prefix) {
                return;
            }
            rows.push(ProfileConfigDiffRow {
                field: prefix.to_owned(),
                current: format_json_value(current),
                replacement: format_json_value(replacement),
            });
        }
    }
}

fn is_hidden_profile_config_diff_field(field: &str) -> bool {
    field == "pool_hash" || field.ends_with(".pool_hash")
}

fn format_json_value(value: serde_json::Value) -> String {
    serde_json::to_string(&value).unwrap_or_else(|_| "null".to_owned())
}
