// SPDX-License-Identifier: FSL-1.1-ALv2

use crate::{
    AppState,
    auth::{
        authorize_admin_generate_request, authorize_missing_profile_request,
        authorize_profile_request,
    },
    error::{GenerateError, bad_request_response, generate_error_response},
    events::record_api_generation_event,
};
use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use hoststamp_core::{
    generator::{self, GenerateOptions, GenerateOverrides, ProfileGeneratedHostname},
    profile::{ProfileConfig, ProfileSlug},
};
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};
use uuid::Uuid;

#[derive(Debug, Serialize)]
pub struct GenerateResponse {
    pub hostnames: Vec<GeneratedHostname>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GeneratedHostname {
    pub hostname: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub atomic_value: Option<i64>,
}

impl GeneratedHostname {
    pub fn plain(hostname: String) -> Self {
        Self {
            hostname,
            profile: None,
            atomic_value: None,
        }
    }

    pub fn profile_backed(profile: &ProfileSlug, generated: ProfileGeneratedHostname) -> Self {
        Self {
            hostname: generated.hostname,
            profile: Some(profile.as_str().to_owned()),
            atomic_value: Some(generated.atomic_value),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenerateQuery {
    pub format: Option<GenerateFormat>,
    pub profile: Option<String>,
    pub count: Option<usize>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapacityQuery {
    pub profile: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RandomQuery {
    pub format: Option<GenerateFormat>,
    pub word1_enabled: Option<bool>,
    pub word1_lengths: Option<String>,
    pub word1_categories: Option<String>,
    pub word2_enabled: Option<bool>,
    pub word2_lengths: Option<String>,
    pub word2_categories: Option<String>,
    pub suffix_enabled: Option<bool>,
    pub suffix_min_length: Option<usize>,
    pub count: Option<usize>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegenerateQuery {
    pub format: Option<GenerateFormat>,
    pub profile: Option<String>,
    pub profile_id: Option<String>,
    pub atomic_value: i64,
    pub count: Option<usize>,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GenerateFormat {
    Plain,
    Json,
}

pub(crate) async fn generate_method_not_allowed() -> Response {
    let mut response = (
        StatusCode::METHOD_NOT_ALLOWED,
        "use POST /api/generate for profile-backed generation",
    )
        .into_response();
    response
        .headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static("POST"));
    response
}

pub(crate) async fn generate_one(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<GenerateQuery>,
) -> Result<Response, Response> {
    let overrides = GenerateOverrides {
        count: query.count,
        ..GenerateOverrides::default()
    };
    let profile = query
        .profile
        .as_deref()
        .map(ProfileSlug::from_str)
        .transpose()
        .map_err(bad_request_response)?;
    let hostnames = generate_with_state(overrides, profile.as_ref(), &state, &headers)
        .await
        .map_err(generate_error_response)?;

    Ok(generate_response(
        query.format.unwrap_or(GenerateFormat::Plain),
        hostnames,
    ))
}

pub(crate) async fn capacity_one(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<CapacityQuery>,
) -> Result<Json<generator::CapacityReport>, Response> {
    let profile = query
        .profile
        .as_deref()
        .map(ProfileSlug::from_str)
        .transpose()
        .map_err(bad_request_response)?;
    let options = capacity_options(profile.as_ref(), &state, &headers)
        .await
        .map_err(generate_error_response)?;
    let report = generator::capacity_report(&options)
        .map_err(|error| bad_request_response(error.to_string()))?;
    Ok(Json(report))
}

pub(crate) async fn random_one(Query(query): Query<RandomQuery>) -> Result<Response, Response> {
    let overrides = random_overrides(&query).map_err(bad_request_response)?;
    let options = GenerateOptions::default().with_overrides(overrides);
    let hostnames = generator::generate_many(options)
        .map(|hostnames| {
            hostnames
                .into_iter()
                .map(GeneratedHostname::plain)
                .collect::<Vec<_>>()
        })
        .map_err(|error| GenerateError::BadRequest(error.to_string()))
        .map_err(generate_error_response)?;

    Ok(generate_response(
        query.format.unwrap_or(GenerateFormat::Plain),
        hostnames,
    ))
}

pub(crate) async fn regenerate_one(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<RegenerateQuery>,
) -> Result<Response, Response> {
    if query.atomic_value < generator::ATOMIC_MIN_VALUE {
        return Err(bad_request_response(format!(
            "atomic value must be at least {}",
            generator::ATOMIC_MIN_VALUE
        )));
    }

    let hostnames = regenerate_with_state(&query, &state, &headers)
        .await
        .map_err(generate_error_response)?;

    Ok(generate_response(
        query.format.unwrap_or(GenerateFormat::Plain),
        hostnames,
    ))
}

fn random_overrides(query: &RandomQuery) -> Result<GenerateOverrides, String> {
    let word1_categories = query
        .word1_categories
        .as_deref()
        .map(generator::parse_categories)
        .transpose()
        .map_err(|error| error.to_string())?;
    let word2_categories = query
        .word2_categories
        .as_deref()
        .map(generator::parse_categories)
        .transpose()
        .map_err(|error| error.to_string())?;
    let word1_lengths = query
        .word1_lengths
        .as_deref()
        .map(generator::parse_lengths)
        .transpose()
        .map_err(|error| error.to_string())?;
    let word2_lengths = query
        .word2_lengths
        .as_deref()
        .map(generator::parse_lengths)
        .transpose()
        .map_err(|error| error.to_string())?;

    let overrides = GenerateOverrides {
        word1_enabled: query.word1_enabled,
        word1_lengths,
        word1_categories,
        word2_enabled: query.word2_enabled,
        word2_lengths,
        word2_categories,
        suffix_enabled: query.suffix_enabled,
        suffix_min_length: query.suffix_min_length,
        count: query.count,
    };

    Ok(overrides)
}

async fn regenerate_with_state(
    query: &RegenerateQuery,
    state: &AppState,
    headers: &HeaderMap,
) -> Result<Vec<GeneratedHostname>, GenerateError> {
    let Some(atomic) = &state.atomic else {
        return Err(GenerateError::BadRequest(
            "profile storage is required for API regeneration".to_owned(),
        ));
    };
    let count = query.count.unwrap_or(generator::DEFAULT_COUNT);
    generator::validate_count(count)
        .map_err(|error| GenerateError::BadRequest(error.to_string()))?;
    let count_offset = i64::try_from(count - 1)
        .map_err(|_| GenerateError::BadRequest("count is too large".to_owned()))?;
    let final_atomic_value = query
        .atomic_value
        .checked_add(count_offset)
        .ok_or_else(|| GenerateError::BadRequest("atomic value range is too large".to_owned()))?;

    let mut store = atomic.store.lock().await;
    let profile = if let Some(profile_id) = query.profile_id.as_deref() {
        if query.profile.is_some() {
            return Err(GenerateError::BadRequest(
                "regenerate accepts either profile or profile_id, not both".to_owned(),
            ));
        }
        authorize_admin_generate_request(headers, &state.auth)?;
        let profile_id = Uuid::parse_str(profile_id).map_err(|error| {
            GenerateError::BadRequest(format!("profile_id is invalid: {error}"))
        })?;
        store
            .load_profile_by_id(profile_id)
            .map_err(|error| GenerateError::BadRequest(error.to_string()))?
    } else {
        let profile_slug = match query.profile.as_deref() {
            Some(profile) => profile.parse().map_err(GenerateError::BadRequest)?,
            None => atomic.profile_slug.clone(),
        };

        let profile = match store.load_profile(&profile_slug) {
            Ok(profile) => profile,
            Err(error) => {
                authorize_missing_profile_request(headers, &state.auth)?;
                return Err(GenerateError::BadRequest(error.to_string()));
            }
        };
        authorize_profile_request(headers, &state.auth, &mut store, &profile)?;
        profile
    };
    if !profile.config.suffix.enabled {
        return Err(GenerateError::BadRequest(format!(
            "profile {:?} cannot regenerate hostnames because suffixes are disabled; atomic values are only tracked when suffixes are enabled",
            profile.slug.as_str()
        )));
    }
    if final_atomic_value > profile.last_atomic_value {
        return Err(GenerateError::BadRequest(format!(
            "profile {:?} has issued {} atomic values; requested range {}..={} includes values that were never generated",
            profile.slug.as_str(),
            profile.last_atomic_value,
            query.atomic_value,
            final_atomic_value
        )));
    }
    if !profile.config.uses_current_generation_contract() {
        return Err(GenerateError::BadRequest(format!(
            "profile {:?} was created with a generation engine, dictionary/blocklist versions, or resolved word pools that do not match this binary; profile-backed generation cannot run safely across generation contract changes",
            profile.slug.as_str()
        )));
    }

    let options = profile.config.to_generate_options(generator::DEFAULT_COUNT);
    generator::validate_generate_options(&options)
        .map_err(|error| GenerateError::BadRequest(error.to_string()))?;
    let hostnames = (query.atomic_value..=final_atomic_value)
        .map(|atomic_value| {
            let hostname = generator::generate_profile_hostname(
                &options,
                profile.id,
                &profile.config_hash,
                atomic_value,
            )
            .map_err(|error| GenerateError::BadRequest(error.to_string()))?;
            Ok(GeneratedHostname::profile_backed(
                &profile.slug,
                ProfileGeneratedHostname {
                    hostname,
                    atomic_value,
                },
            ))
        })
        .collect::<Result<Vec<_>, _>>()?;
    record_api_generation_event(&mut store, "regenerate", &profile, &hostnames);
    Ok(hostnames)
}

fn generate_response(format: GenerateFormat, hostnames: Vec<GeneratedHostname>) -> Response {
    let mut response = match format {
        GenerateFormat::Plain => {
            let mut body = hostnames
                .iter()
                .map(|generated| generated.hostname.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            body.push('\n');
            ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], body).into_response()
        }
        GenerateFormat::Json => Json(GenerateResponse {
            hostnames: hostnames.clone(),
        })
        .into_response(),
    };
    add_generate_metadata_headers(response.headers_mut(), &hostnames);
    response
}

fn add_generate_metadata_headers(headers: &mut HeaderMap, hostnames: &[GeneratedHostname]) {
    let Some(profile) = shared_profile(hostnames) else {
        return;
    };
    if let Ok(value) = HeaderValue::from_str(profile) {
        headers.insert("x-hoststamp-profile", value);
    }

    let atomic_values = hostnames
        .iter()
        .filter_map(|generated| generated.atomic_value)
        .map(|value| value.to_string())
        .collect::<Vec<_>>();
    if atomic_values.is_empty() {
        return;
    }
    if let Ok(value) = HeaderValue::from_str(&atomic_values.join(",")) {
        headers.insert("x-hoststamp-atomic-values", value);
    }
}

fn shared_profile(hostnames: &[GeneratedHostname]) -> Option<&str> {
    let first = hostnames.first()?.profile.as_deref()?;
    hostnames
        .iter()
        .all(|generated| generated.profile.as_deref() == Some(first))
        .then_some(first)
}

async fn generate_with_state(
    overrides: GenerateOverrides,
    profile_override: Option<&ProfileSlug>,
    state: &AppState,
    headers: &HeaderMap,
) -> Result<Vec<GeneratedHostname>, GenerateError> {
    let options = match &state.atomic {
        Some(atomic) => {
            let mut store = atomic.store.lock().await;
            let profile_slug = profile_override.unwrap_or(&atomic.profile_slug);
            let profile = if state.auth.required || profile_override.is_some() {
                store
                    .load_profile(profile_slug)
                    .map_err(|error| GenerateError::BadRequest(error.to_string()))?
            } else {
                store
                    .load_or_seed_profile(profile_slug, &ProfileConfig::default())
                    .map_err(GenerateError::Internal)?
            };
            authorize_profile_request(headers, &state.auth, &mut store, &profile)?;
            let base = profile.config.to_generate_options(state.generate.count);
            let options = base.with_overrides(overrides);

            if options.suffix_enabled {
                generator::validate_generate_options(&options)
                    .map_err(|error| GenerateError::BadRequest(error.to_string()))?;

                let profile_for_event = profile.clone();
                let profile_id = profile.id;
                let profile_slug = profile.slug.clone();
                let config_hash = profile.config_hash;
                let profile_slug_for_output = profile_slug.clone();
                let hostnames =
                    generator::generate_profile_many(options, profile_id, &config_hash, || {
                        store
                            .increment_atomic_value(&profile_slug)
                            .map_err(AtomicStorageError)
                            .map_err(Into::into)
                    })
                    .map(|hostnames| {
                        hostnames
                            .into_iter()
                            .map(|hostname| {
                                GeneratedHostname::profile_backed(
                                    &profile_slug_for_output,
                                    hostname,
                                )
                            })
                            .collect::<Vec<_>>()
                    })
                    .map_err(|error| {
                        if error.downcast_ref::<AtomicStorageError>().is_some() {
                            GenerateError::Internal(error)
                        } else {
                            GenerateError::BadRequest(error.to_string())
                        }
                    })?;
                record_api_generation_event(&mut store, "generate", &profile_for_event, &hostnames);
                return Ok(hostnames);
            }

            let hostnames = generator::generate_many(options)
                .map(|hostnames| {
                    hostnames
                        .into_iter()
                        .map(GeneratedHostname::plain)
                        .collect::<Vec<_>>()
                })
                .map_err(|error| GenerateError::BadRequest(error.to_string()))?;
            record_api_generation_event(&mut store, "generate", &profile, &hostnames);
            return Ok(hostnames);
        }
        None => state.generate.with_overrides(overrides),
    };

    generator::generate_many(options)
        .map(|hostnames| {
            hostnames
                .into_iter()
                .map(GeneratedHostname::plain)
                .collect()
        })
        .map_err(|error| GenerateError::BadRequest(error.to_string()))
}

async fn capacity_options(
    profile_override: Option<&ProfileSlug>,
    state: &AppState,
    headers: &HeaderMap,
) -> Result<GenerateOptions, GenerateError> {
    let Some(atomic) = &state.atomic else {
        return Ok(state.generate.clone());
    };

    let mut store = atomic.store.lock().await;
    let profile_slug = profile_override.unwrap_or(&atomic.profile_slug);
    let profile = if state.auth.required || profile_override.is_some() {
        store
            .load_profile(profile_slug)
            .map_err(|error| GenerateError::BadRequest(error.to_string()))?
    } else {
        store
            .load_or_seed_profile(profile_slug, &ProfileConfig::default())
            .map_err(GenerateError::Internal)?
    };
    authorize_profile_request(headers, &state.auth, &mut store, &profile)?;
    Ok(profile.config.to_generate_options(state.generate.count))
}

#[derive(Debug)]
struct AtomicStorageError(anyhow::Error);

impl fmt::Display for AtomicStorageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "atomic profile storage error: {}", self.0)
    }
}

impl std::error::Error for AtomicStorageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.0.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::admin_internal_response;
    use anyhow::anyhow;
    use std::error::Error;

    #[test]
    fn generate_metadata_headers_skip_missing_atomic_values() {
        let slug = "team-a".parse::<ProfileSlug>().expect("slug");
        let mut headers = HeaderMap::new();
        add_generate_metadata_headers(
            &mut headers,
            &[
                GeneratedHostname {
                    hostname: "alpha-bravo".to_owned(),
                    profile: Some(slug.as_str().to_owned()),
                    atomic_value: None,
                },
                GeneratedHostname {
                    hostname: "charlie-delta".to_owned(),
                    profile: Some(slug.as_str().to_owned()),
                    atomic_value: None,
                },
            ],
        );

        assert_eq!(headers["x-hoststamp-profile"], "team-a");
        assert!(!headers.contains_key("x-hoststamp-atomic-values"));
    }

    #[test]
    fn response_helpers_map_internal_errors() {
        let admin = admin_internal_response(anyhow!("database unavailable"));
        assert_eq!(admin.status(), StatusCode::INTERNAL_SERVER_ERROR);

        let generated = generate_error_response(GenerateError::Internal(anyhow!("database busy")));
        assert_eq!(generated.status(), StatusCode::INTERNAL_SERVER_ERROR);

        let error = AtomicStorageError(anyhow!("locked"));
        assert_eq!(error.source().expect("source").to_string(), "locked");
    }
}
