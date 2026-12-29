// SPDX-License-Identifier: FSL-1.1-ALv2

use crate::{
    AppState, admin_store,
    auth::authorize_admin_request,
    error::{admin_bad_request_response, admin_internal_response},
    events::record_api_profile_token_event,
    profile::parse_slug,
};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use hoststamp_core::{
    auth::{generate_profile_token, profile_token_hash},
    storage::StoredProfileToken,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct ProfileTokensResponse {
    pub tokens: Vec<ProfileTokenResponse>,
}

#[derive(Debug, Serialize)]
pub struct CreatedProfileTokenResponse {
    pub token: ProfileTokenResponse,
    pub profile_token: String,
}

#[derive(Debug, Serialize)]
pub struct ProfileTokenEnvelope {
    pub token: ProfileTokenResponse,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileTokenResponse {
    pub token_id: String,
    pub profile_id: String,
    pub name: String,
    pub created_at_ms: i64,
    pub expires_at_ms: Option<i64>,
    pub last_used_at_ms: Option<i64>,
    pub revoked_at_ms: Option<i64>,
}

impl From<StoredProfileToken> for ProfileTokenResponse {
    fn from(token: StoredProfileToken) -> Self {
        Self {
            token_id: token.token_id,
            profile_id: token.profile_id.to_string(),
            name: token.name,
            created_at_ms: token.created_at_ms,
            expires_at_ms: token.expires_at_ms,
            last_used_at_ms: token.last_used_at_ms,
            revoked_at_ms: token.revoked_at_ms,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateProfileTokenRequest {
    pub name: String,
    pub expires_at_ms: Option<i64>,
}

pub(crate) async fn admin_list_profile_tokens(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
) -> Result<Json<ProfileTokensResponse>, Response> {
    let slug = parse_slug(&slug)?;
    authorize_admin_request(&headers, &state.auth)?;
    let store = admin_store(&state)?;
    let store = store.lock().await;
    let profile = store
        .load_profile(&slug)
        .map_err(admin_bad_request_response)?;
    let tokens = store
        .list_profile_tokens(profile.id)
        .map_err(admin_internal_response)?
        .into_iter()
        .map(Into::into)
        .collect();

    Ok(Json(ProfileTokensResponse { tokens }))
}

pub(crate) async fn admin_create_profile_token(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Json(request): Json<CreateProfileTokenRequest>,
) -> Result<(StatusCode, Json<CreatedProfileTokenResponse>), Response> {
    let slug = parse_slug(&slug)?;
    authorize_admin_request(&headers, &state.auth)?;
    let store = admin_store(&state)?;
    let mut store = store.lock().await;
    let hash_key = state.auth.token_hash_key.as_ref().ok_or_else(|| {
        admin_bad_request_response(format!(
            "{} is required to create profile tokens",
            hoststamp_core::auth::PROFILE_TOKEN_HASH_KEY_ENV
        ))
    })?;
    let profile = store
        .load_profile(&slug)
        .map_err(admin_bad_request_response)?;
    let generated = generate_profile_token();
    let token_hash =
        profile_token_hash(hash_key, &generated.secret).map_err(admin_internal_response)?;
    let token = store
        .create_profile_token(
            profile.id,
            &generated.token_id,
            &request.name,
            token_hash,
            request.expires_at_ms,
        )
        .map_err(admin_bad_request_response)?;
    record_api_profile_token_event(
        &mut store,
        "profile.token.create",
        &profile,
        &token,
        serde_json::json!({ "expires_at_ms": token.expires_at_ms }),
    );

    Ok((
        StatusCode::CREATED,
        Json(CreatedProfileTokenResponse {
            token: token.into(),
            profile_token: generated.token,
        }),
    ))
}

pub(crate) async fn admin_revoke_profile_token(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((slug, token_id)): Path<(String, String)>,
) -> Result<Json<ProfileTokenEnvelope>, Response> {
    let slug = parse_slug(&slug)?;
    authorize_admin_request(&headers, &state.auth)?;
    let store = admin_store(&state)?;
    let mut store = store.lock().await;
    let profile = store
        .load_profile(&slug)
        .map_err(admin_bad_request_response)?;
    let token = store
        .revoke_profile_token(profile.id, &token_id)
        .map_err(admin_bad_request_response)?;
    record_api_profile_token_event(
        &mut store,
        "profile.token.revoke",
        &profile,
        &token,
        serde_json::json!({ "revoked_at_ms": token.revoked_at_ms }),
    );

    Ok(Json(ProfileTokenEnvelope {
        token: token.into(),
    }))
}
