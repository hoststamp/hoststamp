// SPDX-License-Identifier: FSL-1.1-ALv2

use super::ensure_profile_generation_contract_is_current;
use crate::Cli;
use anyhow::Context;
use clap::Args;
use hoststamp_api as server;
use hoststamp_core::{
    config::{self, Overrides},
    generator,
    profile::ProfileConfig,
    storage::{ProfileStore, StoredProfile},
};
use std::{fs, path::PathBuf};

#[derive(Args, Debug, Clone)]
pub(crate) struct ValidateArgs {
    /// Hostname to validate.
    hostname: Option<String>,

    /// Read newline-delimited hostnames from a file.
    #[arg(long, value_name = "PATH")]
    file: Option<PathBuf>,
}

pub(crate) fn lookup(cli: &Cli, hostname: String) -> anyhow::Result<()> {
    if cli.generate.has_capacity_or_count_options() {
        anyhow::bail!("lookup only supports --profile and --json");
    }
    let settings = config::load(Overrides {
        config_path: cli.config.clone(),
        addr: None,
        database_url: cli.database_url.clone(),
    })?;
    let mut store = ProfileStore::open(&settings.database_url)?;
    let profile = store.load_or_seed_profile(&cli.profile, &ProfileConfig::default())?;
    let response = lookup_hostname_response(&hostname, &profile)?;
    if cli.generate.json {
        println!("{}", serde_json::to_string_pretty(&response)?);
    } else {
        print_lookup_response(&response);
    }
    Ok(())
}

pub(crate) fn validate(cli: &Cli, args: ValidateArgs) -> anyhow::Result<()> {
    if cli.generate.has_capacity_or_count_options() {
        anyhow::bail!("validate only supports --profile, --file, and --json");
    }
    let settings = config::load(Overrides {
        config_path: cli.config.clone(),
        addr: None,
        database_url: cli.database_url.clone(),
    })?;
    let mut store = ProfileStore::open(&settings.database_url)?;
    let profile = store.load_or_seed_profile(&cli.profile, &ProfileConfig::default())?;
    let hostnames = validate_input_hostnames(&args)?;
    let results = hostnames
        .iter()
        .map(|hostname| {
            lookup_hostname_response(hostname, &profile).map(|response| ValidateResult {
                hostname: hostname.clone(),
                response,
            })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    print_validate_results(&results, cli.generate.json)?;
    let invalid_count = results
        .iter()
        .filter(|result| !result.response.valid)
        .count();
    if invalid_count > 0 {
        anyhow::bail!("validation failed for {invalid_count} hostname(s)");
    }
    Ok(())
}

pub(crate) fn lookup_hostname_response(
    hostname: &str,
    profile: &StoredProfile,
) -> anyhow::Result<server::LookupResponse> {
    if !profile.config.suffix.enabled {
        anyhow::bail!(
            "profile {:?} cannot lookup hostnames because suffixes are disabled; atomic values are only tracked when suffixes are enabled",
            profile.slug.as_str()
        );
    }
    ensure_profile_generation_contract_is_current(profile)?;
    let options = profile.config.to_generate_options(generator::DEFAULT_COUNT);
    let lookup =
        generator::lookup_profile_hostname(hostname, &options, profile.id, &profile.config_hash)?;
    Ok(server::LookupResponse::profile_backed(
        &profile.slug,
        lookup,
        profile.last_atomic_value,
    ))
}

fn validate_input_hostnames(args: &ValidateArgs) -> anyhow::Result<Vec<String>> {
    match (&args.hostname, &args.file) {
        (Some(hostname), None) => Ok(vec![hostname.clone()]),
        (None, Some(path)) => {
            let contents = fs::read_to_string(path)
                .with_context(|| format!("failed to read validation input {}", path.display()))?;
            let hostnames = contents
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>();
            if hostnames.is_empty() {
                anyhow::bail!(
                    "validation input {} does not contain any hostnames",
                    path.display()
                );
            }
            Ok(hostnames)
        }
        _ => anyhow::bail!("validate requires exactly one hostname or --file <path>"),
    }
}

struct ValidateResult {
    hostname: String,
    response: server::LookupResponse,
}

fn print_validate_results(results: &[ValidateResult], json: bool) -> anyhow::Result<()> {
    if json {
        let results = results
            .iter()
            .map(|result| {
                serde_json::json!({
                    "hostname": result.hostname,
                    "profile": result.response.profile,
                    "atomic_value": result.response.atomic_value,
                    "valid": result.response.valid,
                })
            })
            .collect::<Vec<_>>();
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({ "results": results }))?
        );
        return Ok(());
    }

    println!("hostname\tvalid\tprofile\tatomic_value");
    for result in results {
        println!(
            "{}\t{}\t{}\t{}",
            result.hostname,
            result.response.valid,
            result.response.profile,
            result
                .response
                .atomic_value
                .map(|value| value.to_string())
                .unwrap_or_else(|| "n/a".to_owned())
        );
    }

    Ok(())
}

fn print_lookup_response(response: &server::LookupResponse) {
    println!("[lookup]");
    println!("valid = {}", response.valid);
    println!("profile = {:?}", response.profile);
    match response.atomic_value {
        Some(atomic_value) => println!("atomic_value = {atomic_value}"),
        None => println!("atomic_value = \"n/a\""),
    }
}
