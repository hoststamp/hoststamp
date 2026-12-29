// SPDX-License-Identifier: FSL-1.1-ALv2

use crate::{
    AppState, GeneratedHostname, LOG_TARGET, admin_store,
    auth::authorize_admin_request,
    error::{AdminError, admin_internal_response},
};
use axum::{
    Json,
    extract::{Query, State},
    http::HeaderMap,
    response::Response,
};
use hoststamp_core::{
    profile::ProfileSlug,
    storage::{
        EventFilter, NewEvent, ProfileStore, StoredEvent, StoredProfile, StoredProfileToken,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::str::FromStr;

const EVENT_SOURCE_API: &str = "api";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventsQuery {
    pub profile: Option<String>,
    pub action: Option<String>,
    pub source: Option<String>,
    pub token_name: Option<String>,
    pub since_ms: Option<i64>,
    pub until_ms: Option<i64>,
    pub limit: Option<usize>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct EventsResponse {
    pub events: Vec<EventResponse>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventResponse {
    pub id: String,
    pub created_at_ms: i64,
    pub source: String,
    pub action: String,
    pub profile_slug: Option<String>,
    pub profile_id: Option<String>,
    pub token_id: Option<String>,
    pub token_name: Option<String>,
    pub atomic_start: Option<i64>,
    pub atomic_end: Option<i64>,
    pub metadata: Value,
}

impl From<StoredEvent> for EventResponse {
    fn from(event: StoredEvent) -> Self {
        Self {
            id: event.id.to_string(),
            created_at_ms: event.created_at_ms,
            source: event.source,
            action: event.action,
            profile_slug: event.profile_slug.map(|slug| slug.as_str().to_owned()),
            profile_id: event.profile_id.map(|id| id.to_string()),
            token_id: event.token_id,
            token_name: event.token_name,
            atomic_start: event.atomic_start,
            atomic_end: event.atomic_end,
            metadata: event.metadata,
        }
    }
}

pub(crate) async fn admin_list_events(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<EventsQuery>,
) -> Result<Json<EventsResponse>, Response> {
    authorize_admin_request(&headers, &state.auth)?;
    let filter = event_filter_from_query(query)?;
    let store = admin_store(&state)?;
    let store = store.lock().await;
    let events = store
        .list_events(&filter)
        .map_err(admin_internal_response)?
        .into_iter()
        .map(Into::into)
        .collect();

    Ok(Json(EventsResponse { events }))
}

fn event_filter_from_query(query: EventsQuery) -> Result<EventFilter, AdminError> {
    let profile_slug = query
        .profile
        .as_deref()
        .map(ProfileSlug::from_str)
        .transpose()
        .map_err(AdminError::BadRequest)?;
    let limit = query.limit.unwrap_or(50);
    if limit == 0 || limit > 500 {
        return Err(AdminError::BadRequest(
            "event limit must be between 1 and 500".to_owned(),
        ));
    }
    if let (Some(since_ms), Some(until_ms)) = (query.since_ms, query.until_ms)
        && since_ms > until_ms
    {
        return Err(AdminError::BadRequest(
            "event since_ms must be less than or equal to until_ms".to_owned(),
        ));
    }
    Ok(EventFilter {
        profile_slug,
        action: query.action,
        source: query.source,
        token_name: query.token_name,
        since_ms: query.since_ms,
        until_ms: query.until_ms,
        limit,
    })
}

pub(crate) fn record_api_profile_event(
    store: &mut ProfileStore,
    action: &'static str,
    profile: &StoredProfile,
    metadata: Value,
) {
    let mut event = NewEvent::new(EVENT_SOURCE_API, action);
    event.profile_slug = Some(profile.slug.clone());
    event.profile_id = Some(profile.id);
    event.metadata = metadata;
    if let Err(error) = store.record_event(event) {
        tracing::warn!(target: LOG_TARGET, action, error = %error, "failed to record audit event");
    }
}

pub(crate) fn record_api_profile_token_event(
    store: &mut ProfileStore,
    action: &'static str,
    profile: &StoredProfile,
    token: &StoredProfileToken,
    metadata: Value,
) {
    let mut event = NewEvent::new(EVENT_SOURCE_API, action);
    event.profile_slug = Some(profile.slug.clone());
    event.profile_id = Some(profile.id);
    event.token_id = Some(token.token_id.clone());
    event.token_name = Some(token.name.clone());
    event.metadata = metadata;
    if let Err(error) = store.record_event(event) {
        tracing::warn!(target: LOG_TARGET, action, error = %error, "failed to record audit event");
    }
}

pub(crate) fn record_api_backup_event(
    store: &mut ProfileStore,
    action: &'static str,
    metadata: Value,
) {
    let mut event = NewEvent::new(EVENT_SOURCE_API, action);
    event.metadata = metadata;
    if let Err(error) = store.record_event(event) {
        tracing::warn!(target: LOG_TARGET, action, error = %error, "failed to record audit event");
    }
}

pub(crate) fn record_api_generation_event(
    store: &mut ProfileStore,
    action: &'static str,
    profile: &StoredProfile,
    hostnames: &[GeneratedHostname],
) {
    let mut event = NewEvent::new(EVENT_SOURCE_API, action);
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
