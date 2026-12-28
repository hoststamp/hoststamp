// SPDX-License-Identifier: FSL-1.1-ALv2

use super::{
    events::{record_profile_event, record_profile_token_event},
    load_profile_store,
    output::{hex_string, print_profile_show},
};
use crate::Cli;
use anyhow::Context;
use clap::Subcommand;
use hoststamp_api as server;
use hoststamp_core::{
    auth,
    profile::{self, ProfileAccess, ProfileConfig, ProfileSlug},
    storage::{ProfileStore, StoredProfile, StoredProfileToken},
};
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
};

#[derive(Subcommand, Debug)]
pub(crate) enum ProfileCommand {
    /// List active profiles.
    List,
    /// List active and replaced rows for the selected profile.
    History,
    /// Show the selected active profile.
    Show,
    /// Create the selected profile with default generator settings.
    New,
    /// Clone the selected profile config to a new private profile.
    Clone {
        /// New profile slug to create.
        #[arg(value_parser = profile::parse_profile_slug)]
        target: ProfileSlug,
    },
    /// Delete the selected active profile.
    Delete,
    /// Export the selected active profile as portable JSON.
    Export,
    /// Import a portable profile JSON export.
    Import {
        /// Path to a JSON profile export.
        path: PathBuf,
    },
    /// Set the selected profile's API access mode.
    SetAccess {
        /// Profile API access mode.
        #[arg(long, value_parser = parse_profile_access)]
        access: ProfileAccess,
    },
    /// Manage profile-scoped API tokens.
    Token {
        #[command(subcommand)]
        command: ProfileTokenCommand,
    },
    /// Reset the selected profile's stored atomic value.
    ResetAtomicValue {
        /// Stored atomic value to reset to.
        #[arg(long, value_parser = parse_stored_atomic_value)]
        atomic_value: i64,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum ProfileTokenCommand {
    /// Create a profile token and print the secret once.
    Create {
        /// Human-readable token name.
        #[arg(long)]
        name: String,
        /// Optional Unix timestamp in milliseconds when this token expires.
        #[arg(long, value_parser = parse_token_expiration)]
        expires_at_ms: Option<i64>,
    },
    /// List profile tokens.
    List,
    /// Revoke a profile token.
    Revoke {
        /// Token ID to revoke.
        token_id: String,
    },
}

pub(crate) fn run(cli: &Cli, command: ProfileCommand) -> anyhow::Result<()> {
    let (settings, mut store) = load_profile_store(cli.config.clone(), cli.database_url.clone())?;
    match command {
        ProfileCommand::List => {
            print_profile_list(&store.list_profiles()?);
            Ok(())
        }
        ProfileCommand::History => {
            if cli.profile.as_str() == profile::DEFAULT_PROFILE_SLUG {
                store.load_or_seed_profile(&cli.profile, &ProfileConfig::default())?;
            }
            let history = store.list_profile_history(&cli.profile)?;
            if history.is_empty() {
                anyhow::bail!("profile {:?} does not exist", cli.profile.as_str());
            }
            print_profile_history(&history);
            Ok(())
        }
        ProfileCommand::Show => {
            let profile = if cli.profile.as_str() == profile::DEFAULT_PROFILE_SLUG {
                store.load_or_seed_profile(&cli.profile, &ProfileConfig::default())?
            } else {
                store.load_profile(&cli.profile)?
            };
            print_profile_show(&profile);
            Ok(())
        }
        ProfileCommand::New => {
            let profile = store.create_profile(&cli.profile, &ProfileConfig::default())?;
            record_profile_event(
                &mut store,
                "profile.create",
                &profile,
                serde_json::json!({ "access": profile.access.to_string() }),
            );
            print_profile_show(&profile);
            Ok(())
        }
        ProfileCommand::Clone { target } => {
            let source = store.load_profile(&cli.profile)?;
            let profile = store.clone_profile(&cli.profile, &target)?;
            record_profile_event(
                &mut store,
                "profile.clone",
                &profile,
                serde_json::json!({
                    "source_profile_slug": source.slug.as_str(),
                    "source_profile_id": source.id.to_string(),
                    "source_access": source.access.to_string(),
                    "source_config_hash": hex_string(&source.config_hash),
                    "config_hash": hex_string(&profile.config_hash),
                    "access": profile.access.to_string(),
                }),
            );
            print_profile_show(&profile);
            Ok(())
        }
        ProfileCommand::Delete => {
            let profile = store.load_profile(&cli.profile)?;
            confirm_profile_delete(&profile)?;
            store.delete_profile(&cli.profile)?;
            record_profile_event(
                &mut store,
                "profile.delete",
                &profile,
                serde_json::json!({ "last_atomic_value": profile.last_atomic_value }),
            );
            println!("deleted profile {:?}", cli.profile.as_str());
            Ok(())
        }
        ProfileCommand::Export => {
            let profile = store.load_profile(&cli.profile)?;
            record_profile_event(
                &mut store,
                "profile.export",
                &profile,
                serde_json::json!({ "last_atomic_value": profile.last_atomic_value }),
            );
            let export = server::ProfileExport {
                format: server::PROFILE_EXPORT_FORMAT,
                id: profile.id.to_string(),
                slug: profile.slug.as_str().to_owned(),
                access: profile.access,
                last_atomic_value: profile.last_atomic_value,
                config_hash: hex_string(&profile.config_hash),
                config: profile.config,
            };
            println!("{}", serde_json::to_string_pretty(&export)?);
            Ok(())
        }
        ProfileCommand::Import { path } => {
            let contents = fs::read_to_string(&path)
                .with_context(|| format!("failed to read profile import {}", path.display()))?;
            let request: server::ImportProfileRequest = serde_json::from_str(&contents)
                .with_context(|| format!("failed to parse profile import {}", path.display()))?;
            let existing = request
                .slug
                .parse::<ProfileSlug>()
                .ok()
                .and_then(|slug| store.load_profile(&slug).ok());
            let profile = import_profile_request(&mut store, request)?;
            record_profile_event(
                &mut store,
                "profile.import",
                &profile,
                serde_json::json!({
                    "replaced_profile_id": existing.map(|profile| profile.id.to_string()),
                    "last_atomic_value": profile.last_atomic_value,
                }),
            );
            print_profile_show(&profile);
            Ok(())
        }
        ProfileCommand::SetAccess { access } => {
            let profile = store.set_profile_access(&cli.profile, access)?;
            record_profile_event(
                &mut store,
                "profile.access.set",
                &profile,
                serde_json::json!({ "access": profile.access.to_string() }),
            );
            print_profile_show(&profile);
            Ok(())
        }
        ProfileCommand::Token { command } => match command {
            ProfileTokenCommand::Create {
                name,
                expires_at_ms,
            } => {
                let hash_key = settings.auth.token_hash_key.as_ref().ok_or_else(|| {
                    anyhow::anyhow!(
                        "{} is required to create profile tokens",
                        auth::PROFILE_TOKEN_HASH_KEY_ENV
                    )
                })?;
                let profile =
                    store.load_or_seed_profile(&cli.profile, &ProfileConfig::default())?;
                let generated = auth::generate_profile_token();
                let token_hash = auth::profile_token_hash(hash_key, &generated.secret)?;
                let token = store.create_profile_token(
                    profile.id,
                    &generated.token_id,
                    &name,
                    token_hash,
                    expires_at_ms,
                )?;
                record_profile_token_event(
                    &mut store,
                    "profile.token.create",
                    &profile,
                    &token,
                    serde_json::json!({ "expires_at_ms": token.expires_at_ms }),
                );
                print_profile_token(&token);
                println!("token = {:?}", generated.token);
                Ok(())
            }
            ProfileTokenCommand::List => {
                let profile = store.load_profile(&cli.profile)?;
                print_profile_token_list(&store.list_profile_tokens(profile.id)?);
                Ok(())
            }
            ProfileTokenCommand::Revoke { token_id } => {
                let profile = store.load_profile(&cli.profile)?;
                let token = store.revoke_profile_token(profile.id, &token_id)?;
                record_profile_token_event(
                    &mut store,
                    "profile.token.revoke",
                    &profile,
                    &token,
                    serde_json::json!({ "revoked_at_ms": token.revoked_at_ms }),
                );
                print_profile_token(&token);
                Ok(())
            }
        },
        ProfileCommand::ResetAtomicValue { atomic_value } => {
            let profile = store.load_profile(&cli.profile)?;
            confirm_atomic_value_reset(&profile, atomic_value)?;
            let profile = store.reset_atomic_value(&cli.profile, atomic_value)?;
            record_profile_event(
                &mut store,
                "profile.atomic.reset",
                &profile,
                serde_json::json!({ "atomic_value": atomic_value }),
            );
            print_profile_show(&profile);
            Ok(())
        }
    }
}

fn import_profile_request(
    store: &mut ProfileStore,
    request: server::ImportProfileRequest,
) -> anyhow::Result<StoredProfile> {
    let validated =
        server::validate_import_profile_request(&request).map_err(anyhow::Error::msg)?;
    let id = validated.id;
    let slug = validated.slug;

    let existing = store.load_profile(&slug).ok();
    if existing.as_ref().is_some_and(|profile| {
        profile.id != id
            || profile.access != request.access
            || profile.config != request.config
            || profile.last_atomic_value != request.last_atomic_value
    }) {
        confirm_profile_import_replacement(&slug)?;
    }

    store.import_profile(
        &slug,
        id,
        request.access,
        &request.config,
        request.last_atomic_value,
    )
}

fn print_profile_list(profiles: &[StoredProfile]) {
    println!("slug\tid\taccess\tlast_atomic_value");
    for profile in profiles {
        println!(
            "{}\t{}\t{}\t{}",
            profile.slug.as_str(),
            profile.id,
            profile.access,
            profile.last_atomic_value
        );
    }
}

fn print_profile_history(profiles: &[StoredProfile]) {
    println!(
        "slug\tid\tstate\taccess\tlast_atomic_value\tcreated_at_ms\tupdated_at_ms\treplaced_at_ms\treplaced_by_id"
    );
    for profile in profiles {
        let state = if profile.replaced_at_ms.is_some() {
            "replaced"
        } else {
            "active"
        };
        println!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            profile.slug.as_str(),
            profile.id,
            state,
            profile.access,
            profile.last_atomic_value,
            profile.created_at_ms,
            profile.updated_at_ms,
            profile
                .replaced_at_ms
                .map(|value| value.to_string())
                .unwrap_or_else(|| "n/a".to_owned()),
            profile
                .replaced_by_id
                .map(|value| value.to_string())
                .unwrap_or_else(|| "n/a".to_owned())
        );
    }
}

fn print_profile_token_list(tokens: &[StoredProfileToken]) {
    println!("token_id\tname\tcreated_at_ms\texpires_at_ms\tlast_used_at_ms\trevoked_at_ms");
    for token in tokens {
        println!(
            "{}\t{}\t{}\t{}\t{}\t{}",
            token.token_id,
            token.name,
            token.created_at_ms,
            token
                .expires_at_ms
                .map(|value| value.to_string())
                .unwrap_or_else(|| "n/a".to_owned()),
            token
                .last_used_at_ms
                .map(|value| value.to_string())
                .unwrap_or_else(|| "n/a".to_owned()),
            token
                .revoked_at_ms
                .map(|value| value.to_string())
                .unwrap_or_else(|| "n/a".to_owned())
        );
    }
}

fn print_profile_token(token: &StoredProfileToken) {
    println!("[profile.token]");
    println!("token_id = {:?}", token.token_id);
    println!("profile_id = {:?}", token.profile_id.to_string());
    println!("name = {:?}", token.name);
    println!("created_at_ms = {}", token.created_at_ms);
    println!(
        "expires_at_ms = {}",
        token
            .expires_at_ms
            .map(|value| value.to_string())
            .unwrap_or_else(|| "n/a".to_owned())
    );
    println!(
        "last_used_at_ms = {}",
        token
            .last_used_at_ms
            .map(|value| value.to_string())
            .unwrap_or_else(|| "n/a".to_owned())
    );
    println!(
        "revoked_at_ms = {}",
        token
            .revoked_at_ms
            .map(|value| value.to_string())
            .unwrap_or_else(|| "n/a".to_owned())
    );
}

fn parse_stored_atomic_value(value: &str) -> Result<i64, String> {
    let atomic_value = value
        .parse::<i64>()
        .map_err(|source| format!("invalid atomic value {value:?}: {source}"))?;
    if atomic_value < 0 {
        return Err("atomic value must be at least 0".to_owned());
    }
    Ok(atomic_value)
}

fn parse_token_expiration(value: &str) -> Result<i64, String> {
    let expires_at_ms = value
        .parse::<i64>()
        .map_err(|source| format!("invalid token expiration {value:?}: {source}"))?;
    if expires_at_ms <= 0 {
        return Err(
            "token expiration must be a positive Unix timestamp in milliseconds".to_owned(),
        );
    }
    Ok(expires_at_ms)
}

fn parse_profile_access(value: &str) -> Result<ProfileAccess, String> {
    value.parse()
}

fn confirm_profile_delete(profile: &StoredProfile) -> anyhow::Result<()> {
    let mut stderr = io::stderr();
    writeln!(
        stderr,
        "Deleting profile {:?} removes it from active profile selection.",
        profile.slug.as_str()
    )?;
    writeln!(
        stderr,
        "Previously generated names can no longer be regenerated through the active profile slug."
    )?;
    write!(
        stderr,
        "Type the profile slug ({}) to continue: ",
        profile.slug.as_str()
    )?;
    stderr.flush()?;

    let mut first = String::new();
    if io::stdin().read_line(&mut first)? == 0 {
        anyhow::bail!("profile deletion requires interactive confirmation");
    }
    if first.trim() != profile.slug.as_str() {
        anyhow::bail!("profile deletion cancelled");
    }

    write!(stderr, "Type delete to confirm profile deletion: ")?;
    stderr.flush()?;

    let mut second = String::new();
    if io::stdin().read_line(&mut second)? == 0 {
        anyhow::bail!("profile deletion requires interactive confirmation");
    }
    if !second.trim().eq_ignore_ascii_case("delete") {
        anyhow::bail!("profile deletion cancelled");
    }

    Ok(())
}

fn confirm_atomic_value_reset(profile: &StoredProfile, atomic_value: i64) -> anyhow::Result<()> {
    let mut stderr = io::stderr();
    writeln!(
        stderr,
        "Resetting profile {:?} changes its stored atomic value from {} to {}.",
        profile.slug.as_str(),
        profile.last_atomic_value,
        atomic_value
    )?;
    writeln!(
        stderr,
        "Lower values can duplicate previously issued names; higher values skip part of the sequence."
    )?;
    if atomic_value == i64::MAX {
        writeln!(
            stderr,
            "The next profile-backed generation will fail because the atomic counter is exhausted."
        )?;
    } else {
        writeln!(
            stderr,
            "The next profile-backed generation will use atomic value {}.",
            atomic_value + 1
        )?;
    }
    write!(
        stderr,
        "Type the profile slug ({}) to continue: ",
        profile.slug.as_str()
    )?;
    stderr.flush()?;

    let mut first = String::new();
    if io::stdin().read_line(&mut first)? == 0 {
        anyhow::bail!("atomic value reset requires interactive confirmation");
    }
    if first.trim() != profile.slug.as_str() {
        anyhow::bail!("atomic value reset cancelled");
    }

    write!(stderr, "Type reset to confirm atomic value reset: ")?;
    stderr.flush()?;

    let mut second = String::new();
    if io::stdin().read_line(&mut second)? == 0 {
        anyhow::bail!("atomic value reset requires interactive confirmation");
    }
    if !second.trim().eq_ignore_ascii_case("reset") {
        anyhow::bail!("atomic value reset cancelled");
    }

    Ok(())
}

fn confirm_profile_import_replacement(slug: &ProfileSlug) -> anyhow::Result<()> {
    let mut stderr = io::stderr();
    writeln!(
        stderr,
        "Importing profile {:?} will replace the active profile row.",
        slug.as_str()
    )?;
    writeln!(
        stderr,
        "This can change its profile UUID, access mode, configuration, and stored atomic value."
    )?;
    write!(
        stderr,
        "Type the profile slug ({}) to continue: ",
        slug.as_str()
    )?;
    stderr.flush()?;

    let mut first = String::new();
    if io::stdin().read_line(&mut first)? == 0 {
        anyhow::bail!("profile import replacement requires interactive confirmation");
    }
    if first.trim() != slug.as_str() {
        anyhow::bail!("profile import replacement cancelled");
    }

    write!(stderr, "Type replace to confirm profile import: ")?;
    stderr.flush()?;

    let mut second = String::new();
    if io::stdin().read_line(&mut second)? == 0 {
        anyhow::bail!("profile import replacement requires interactive confirmation");
    }
    if !second.trim().eq_ignore_ascii_case("replace") {
        anyhow::bail!("profile import replacement cancelled");
    }

    Ok(())
}
