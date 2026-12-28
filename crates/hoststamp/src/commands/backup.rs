// SPDX-License-Identifier: FSL-1.1-ALv2

use super::{
    events::{record_backup_event, record_backup_import_event},
    load_profile_store,
};
use crate::Cli;
use anyhow::Context;
use clap::Subcommand;
use hoststamp_api as server;
use hoststamp_core::storage::BackupRestoreReport;
use std::{fs, path::PathBuf};

#[derive(Subcommand, Debug)]
pub(crate) enum BackupCommand {
    /// Export profiles, token metadata, and retained audit events as JSON.
    Export,
    /// Import a backup bundle into an empty profile database.
    Import {
        /// Path to a JSON backup bundle.
        path: PathBuf,
    },
}

pub(crate) fn run(cli: &Cli, command: BackupCommand) -> anyhow::Result<()> {
    match command {
        BackupCommand::Export => {
            let (_settings, mut store) =
                load_profile_store(cli.config.clone(), cli.database_url.clone())?;
            let snapshot = store.backup_snapshot()?;
            let profile_count = snapshot.profiles.len();
            let profile_token_count = snapshot.profile_tokens.len();
            let event_count = snapshot.events.len();
            let payload = server::backup_export_payload(snapshot).map_err(anyhow::Error::msg)?;
            record_backup_event(
                &mut store,
                serde_json::json!({
                    "profile_count": profile_count,
                    "profile_token_count": profile_token_count,
                    "event_count": event_count,
                }),
            );
            println!("{}", serde_json::to_string_pretty(&payload)?);
            Ok(())
        }
        BackupCommand::Import { path } => {
            let contents = fs::read_to_string(&path)
                .with_context(|| format!("failed to read backup import {}", path.display()))?;
            let bundle: server::BackupBundle = serde_json::from_str(&contents)
                .with_context(|| format!("failed to parse backup import {}", path.display()))?;
            let snapshot = server::backup_import_snapshot(bundle).map_err(anyhow::Error::msg)?;
            let (_settings, mut store) =
                load_profile_store(cli.config.clone(), cli.database_url.clone())?;
            let report = store.restore_backup(snapshot)?;
            record_backup_import_event(
                &mut store,
                serde_json::json!({
                    "profile_count": report.profile_count,
                    "event_count": report.event_count,
                    "skipped_profile_token_count": report.skipped_profile_token_count,
                }),
            );
            print_backup_import_report(&report, cli.generate.json)?;
            Ok(())
        }
    }
}

fn print_backup_import_report(report: &BackupRestoreReport, json: bool) -> anyhow::Result<()> {
    if report.skipped_profile_token_count > 0 {
        eprintln!(
            "warning: skipped profile token metadata because backup bundles do not include token secrets or token hashes"
        );
    }

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "profile_count": report.profile_count,
                "event_count": report.event_count,
                "skipped_profile_token_count": report.skipped_profile_token_count,
            }))?
        );
        return Ok(());
    }

    println!("imported_profiles = {}", report.profile_count);
    println!("imported_events = {}", report.event_count);
    println!(
        "skipped_profile_tokens = {}",
        report.skipped_profile_token_count
    );
    Ok(())
}
