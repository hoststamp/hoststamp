// SPDX-License-Identifier: FSL-1.1-ALv2

use super::{LOG_TARGET, load_profile_store};
use crate::Cli;
use clap::Args;
use hoststamp_api as server;
use hoststamp_core::{
    profile::{self, ProfileSlug},
    storage::{
        EventFilter, NewEvent, ProfileStore, StoredEvent, StoredProfile, StoredProfileToken,
    },
};

const EVENT_SOURCE_CLI: &str = "cli";

#[derive(Args, Debug, Clone)]
pub(crate) struct EventsArgs {
    /// Filter events to a profile slug.
    #[arg(long, value_name = "SLUG", value_parser = profile::parse_profile_slug)]
    profile_slug: Option<ProfileSlug>,

    /// Filter events by action.
    #[arg(long)]
    action: Option<String>,

    /// Filter events by source.
    #[arg(long)]
    source: Option<String>,

    /// Filter events by token name.
    #[arg(long)]
    token_name: Option<String>,

    /// Include events at or after this Unix timestamp in milliseconds.
    #[arg(long)]
    since_ms: Option<i64>,

    /// Include events at or before this Unix timestamp in milliseconds.
    #[arg(long)]
    until_ms: Option<i64>,

    /// Maximum number of events to print.
    #[arg(long, default_value_t = 50, value_parser = parse_event_limit)]
    limit: usize,
}

impl EventsArgs {
    fn filter(self) -> EventFilter {
        EventFilter {
            profile_slug: self.profile_slug,
            action: self.action,
            source: self.source,
            token_name: self.token_name,
            since_ms: self.since_ms,
            until_ms: self.until_ms,
            limit: self.limit,
        }
    }
}

pub(crate) fn run(cli: &Cli, args: EventsArgs) -> anyhow::Result<()> {
    let (_settings, store) = load_profile_store(cli.config.clone(), cli.database_url.clone())?;
    let events = store.list_events(&args.filter())?;
    if cli.generate.json {
        let events = events
            .into_iter()
            .map(server::EventResponse::from)
            .collect::<Vec<_>>();
        println!(
            "{}",
            serde_json::to_string_pretty(&server::EventsResponse { events })?
        );
    } else {
        print_event_list(&events)?;
    }
    Ok(())
}

fn print_event_list(events: &[StoredEvent]) -> anyhow::Result<()> {
    println!(
        "created_at_ms\tsource\taction\tprofile_slug\tprofile_id\ttoken_name\ttoken_id\tatomic_range\tmetadata"
    );
    for event in events {
        println!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            event.created_at_ms,
            event.source,
            event.action,
            event
                .profile_slug
                .as_ref()
                .map(ProfileSlug::as_str)
                .unwrap_or("n/a"),
            event
                .profile_id
                .map(|value| value.to_string())
                .unwrap_or_else(|| "n/a".to_owned()),
            event.token_name.as_deref().unwrap_or("n/a"),
            event.token_id.as_deref().unwrap_or("n/a"),
            format_atomic_range(event.atomic_start, event.atomic_end),
            serde_json::to_string(&event.metadata)?,
        );
    }
    Ok(())
}

fn format_atomic_range(start: Option<i64>, end: Option<i64>) -> String {
    match (start, end) {
        (Some(start), Some(end)) if start == end => start.to_string(),
        (Some(start), Some(end)) => format!("{start}-{end}"),
        _ => "n/a".to_owned(),
    }
}

fn parse_event_limit(value: &str) -> Result<usize, String> {
    let limit = value
        .parse::<usize>()
        .map_err(|source| format!("invalid event limit {value:?}: {source}"))?;
    if limit == 0 || limit > 500 {
        return Err("event limit must be between 1 and 500".to_owned());
    }
    Ok(limit)
}

pub(crate) fn record_profile_event(
    store: &mut ProfileStore,
    action: &'static str,
    profile: &StoredProfile,
    metadata: serde_json::Value,
) {
    let mut event = NewEvent::new(EVENT_SOURCE_CLI, action);
    event.profile_slug = Some(profile.slug.clone());
    event.profile_id = Some(profile.id);
    event.metadata = metadata;
    if let Err(error) = store.record_event(event) {
        tracing::warn!(target: LOG_TARGET, action, error = %error, "failed to record audit event");
    }
}

pub(crate) fn record_profile_token_event(
    store: &mut ProfileStore,
    action: &'static str,
    profile: &StoredProfile,
    token: &StoredProfileToken,
    metadata: serde_json::Value,
) {
    let mut event = NewEvent::new(EVENT_SOURCE_CLI, action);
    event.profile_slug = Some(profile.slug.clone());
    event.profile_id = Some(profile.id);
    event.token_id = Some(token.token_id.clone());
    event.token_name = Some(token.name.clone());
    event.metadata = metadata;
    if let Err(error) = store.record_event(event) {
        tracing::warn!(target: LOG_TARGET, action, error = %error, "failed to record audit event");
    }
}

pub(crate) fn record_backup_event(store: &mut ProfileStore, metadata: serde_json::Value) {
    let mut event = NewEvent::new(EVENT_SOURCE_CLI, "backup.export");
    event.metadata = metadata;
    if let Err(error) = store.record_event(event) {
        tracing::warn!(target: LOG_TARGET, action = "backup.export", error = %error, "failed to record audit event");
    }
}

pub(crate) fn record_backup_import_event(store: &mut ProfileStore, metadata: serde_json::Value) {
    let mut event = NewEvent::new(EVENT_SOURCE_CLI, "backup.import");
    event.metadata = metadata;
    if let Err(error) = store.record_event(event) {
        tracing::warn!(target: LOG_TARGET, action = "backup.import", error = %error, "failed to record audit event");
    }
}

pub(crate) fn record_generation_event(
    store: &mut ProfileStore,
    action: &'static str,
    profile: &StoredProfile,
    hostnames: &[server::GeneratedHostname],
) {
    let mut event = NewEvent::new(EVENT_SOURCE_CLI, action);
    event.profile_slug = Some(profile.slug.clone());
    event.profile_id = Some(profile.id);
    if let (Some(first), Some(last)) = (
        hostnames.iter().find_map(|hostname| hostname.atomic_value),
        hostnames
            .iter()
            .rev()
            .find_map(|hostname| hostname.atomic_value),
    ) {
        event.atomic_start = Some(first);
        event.atomic_end = Some(last);
    }
    event.metadata = serde_json::json!({ "count": hostnames.len() });
    if let Err(error) = store.record_event(event) {
        tracing::warn!(target: LOG_TARGET, action, error = %error, "failed to record audit event");
    }
}
