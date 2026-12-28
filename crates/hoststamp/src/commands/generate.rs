// SPDX-License-Identifier: FSL-1.1-ALv2

use super::{
    config::ConfigSetArgs, ensure_profile_generation_contract_is_current,
    events::record_generation_event,
};
use crate::Cli;
use clap::Args;
use hoststamp_api as server;
use hoststamp_core::{
    config::{self, Overrides},
    generator::{self, GenerateOptions, ProfileGeneratedHostname},
    profile::ProfileConfig,
    storage::{ProfileStore, StoredProfile},
};
use uuid::Uuid;

#[derive(Args, Debug, Clone)]
pub(crate) struct RandomArgs {
    #[command(flatten)]
    config: ConfigSetArgs,
}

pub(crate) fn generate(cli: &Cli) -> anyhow::Result<()> {
    let settings = config::load(Overrides {
        config_path: cli.config.clone(),
        addr: None,
        database_url: cli.database_url.clone(),
    })?;
    let mut store = ProfileStore::open(&settings.database_url)?;
    let profile = store.load_or_seed_profile(&cli.profile, &ProfileConfig::default())?;
    let base = profile.config.to_generate_options(generator::DEFAULT_COUNT);
    let options = cli.generate.options(base);
    if cli.generate.capacity {
        print_capacity_report(&options, cli.generate.json)?;
        return Ok(());
    }
    ensure_profile_generation_contract_is_current(&profile)?;
    generator::validate_generate_options(&options)?;
    let hostnames = generate_with_profile(options, &mut store, &profile)?;
    record_generation_event(&mut store, "generate", &profile, &hostnames);
    if cli.generate.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&server::GenerateResponse { hostnames })?
        );
    } else {
        for generated in hostnames {
            println!("{}", generated.hostname);
        }
    }
    Ok(())
}

pub(crate) fn random(cli: &Cli, args: RandomArgs) -> anyhow::Result<()> {
    let options = cli.generate.options(
        args.config
            .apply(ProfileConfig::default())?
            .to_generate_options(generator::DEFAULT_COUNT),
    );
    if cli.generate.capacity {
        print_capacity_report(&options, cli.generate.json)?;
        return Ok(());
    }
    generator::validate_generate_options(&options)?;
    let hostnames = generator::generate_many(options)?
        .into_iter()
        .map(server::GeneratedHostname::plain)
        .collect::<Vec<_>>();
    if cli.generate.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&server::GenerateResponse { hostnames })?
        );
    } else {
        for generated in hostnames {
            println!("{}", generated.hostname);
        }
    }
    Ok(())
}

pub(crate) fn regenerate(
    cli: &Cli,
    profile_id: Option<Uuid>,
    atomic_value: i64,
) -> anyhow::Result<()> {
    if cli.generate.has_unsupported_regenerate_options() {
        anyhow::bail!(
            "regenerate only supports --profile, --profile-id, --atomic-value, --count, and --json"
        );
    }
    let settings = config::load(Overrides {
        config_path: cli.config.clone(),
        addr: None,
        database_url: cli.database_url.clone(),
    })?;
    let mut store = ProfileStore::open(&settings.database_url)?;
    let count = cli.generate.count.unwrap_or(generator::DEFAULT_COUNT);
    let profile = match profile_id {
        Some(profile_id) => store.load_profile_by_id(profile_id)?,
        None => store.load_or_seed_profile(&cli.profile, &ProfileConfig::default())?,
    };
    let hostnames = regenerate_profile_hostnames(&profile, atomic_value, count)?;
    record_generation_event(&mut store, "regenerate", &profile, &hostnames);
    if cli.generate.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&server::GenerateResponse { hostnames })?
        );
    } else {
        for generated in hostnames {
            println!("{}", generated.hostname);
        }
    }
    Ok(())
}

fn generate_with_profile(
    options: GenerateOptions,
    store: &mut ProfileStore,
    profile: &StoredProfile,
) -> anyhow::Result<Vec<server::GeneratedHostname>> {
    if options.suffix_enabled {
        let profile_id = profile.id;
        let profile_slug = profile.slug.clone();
        let config_hash = profile.config_hash;
        return generator::generate_profile_many(options, profile_id, &config_hash, || {
            store.increment_atomic_value(&profile_slug)
        })
        .map(|hostnames| {
            hostnames
                .into_iter()
                .map(|hostname| server::GeneratedHostname::profile_backed(&profile_slug, hostname))
                .collect()
        });
    }

    generator::generate_many(options).map(|hostnames| {
        hostnames
            .into_iter()
            .map(server::GeneratedHostname::plain)
            .collect()
    })
}

fn regenerate_profile_hostnames(
    profile: &StoredProfile,
    atomic_value: i64,
    count: usize,
) -> anyhow::Result<Vec<server::GeneratedHostname>> {
    if !profile.config.suffix.enabled {
        anyhow::bail!(
            "profile {:?} cannot regenerate hostnames because suffixes are disabled; atomic values are only tracked when suffixes are enabled",
            profile.slug.as_str()
        );
    }
    generator::validate_count(count)?;
    let count_offset = i64::try_from(count - 1)?;
    let final_atomic_value = atomic_value
        .checked_add(count_offset)
        .ok_or_else(|| anyhow::anyhow!("atomic value range is too large"))?;
    if final_atomic_value > profile.last_atomic_value {
        anyhow::bail!(
            "profile {:?} has issued {} atomic values; requested range {}..={} includes values that were never generated",
            profile.slug.as_str(),
            profile.last_atomic_value,
            atomic_value,
            final_atomic_value
        );
    }
    ensure_profile_generation_contract_is_current(profile)?;
    let options = profile.config.to_generate_options(count);
    generator::validate_generate_options(&options)?;
    (atomic_value..=final_atomic_value)
        .map(|atomic_value| {
            let hostname = generator::generate_profile_hostname(
                &options,
                profile.id,
                &profile.config_hash,
                atomic_value,
            )?;
            Ok(server::GeneratedHostname::profile_backed(
                &profile.slug,
                ProfileGeneratedHostname {
                    hostname,
                    atomic_value,
                },
            ))
        })
        .collect()
}

pub(crate) fn print_capacity_report(options: &GenerateOptions, json: bool) -> anyhow::Result<()> {
    let report = generator::capacity_report(options)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    println!(
        "word1_words\t{}",
        report
            .word1_count
            .map(format_usize)
            .unwrap_or_else(|| "disabled".to_owned())
    );
    println!(
        "word2_words\t{}",
        report
            .word2_count
            .map(format_usize)
            .unwrap_or_else(|| "disabled".to_owned())
    );
    println!(
        "overlapping_words\t{}",
        format_usize(report.overlapping_words)
    );
    println!(
        "unique_word_combinations\t{}",
        format_u128(report.unique_word_combinations)
    );
    if report.suffix_enabled {
        println!(
            "fixed_suffix_variants\t{}",
            format_decimal(report.suffix_variants.as_deref().unwrap_or("0"))
        );
        println!("suffix_bits\t{}", report.suffix_bits.unwrap_or(0));
        if let Some(max_value) = report.random_fallback_max_value {
            println!("random_fallback_min_value\t1");
            println!(
                "random_fallback_max_value\t{}",
                format_decimal(&max_value.to_string())
            );
        } else {
            println!("random_fallback_min_value\tn/a");
            println!("random_fallback_max_value\tn/a");
        }
        if let Some(max_value) = report.atomic_storage_max_value {
            println!("atomic_min_value\t1");
            println!(
                "atomic_storage_max_value\t{}",
                format_decimal(&max_value.to_string())
            );
        } else {
            println!("atomic_min_value\tn/a");
            println!("atomic_storage_max_value\tn/a");
        }
    } else {
        println!("fixed_suffix_variants\tdisabled");
        println!("suffix_bits\t0");
        println!("random_fallback_min_value\tdisabled");
        println!("random_fallback_max_value\tdisabled");
        println!("atomic_min_value\tdisabled");
        println!("atomic_storage_max_value\tdisabled");
    }
    println!("total_variants\t{}", format_decimal(&report.total_variants));

    Ok(())
}

fn format_usize(value: usize) -> String {
    format_decimal(&value.to_string())
}

fn format_u128(value: u128) -> String {
    format_decimal(&value.to_string())
}

fn format_decimal(value: &str) -> String {
    let mut formatted = String::with_capacity(value.len() + value.len() / 3);
    for (index, digit) in value.chars().rev().enumerate() {
        if index > 0 && index % 3 == 0 {
            formatted.push(',');
        }
        formatted.push(digit);
    }
    formatted.chars().rev().collect()
}

pub(crate) fn parse_atomic_value(value: &str) -> Result<i64, String> {
    let atomic_value = value
        .parse::<i64>()
        .map_err(|source| format!("invalid atomic value {value:?}: {source}"))?;
    if atomic_value < generator::ATOMIC_MIN_VALUE {
        return Err(format!(
            "atomic value must be at least {}",
            generator::ATOMIC_MIN_VALUE
        ));
    }
    Ok(atomic_value)
}
