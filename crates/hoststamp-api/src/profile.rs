// SPDX-License-Identifier: FSL-1.1-ALv2

use crate::{
    AppState, admin_store,
    auth::authorize_admin_request,
    error::{AdminError, admin_bad_request_response, admin_internal_response},
    events::record_api_profile_event,
};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use hoststamp_core::{
    generator,
    profile::{ProfileAccess, ProfileConfig, ProfileSlug},
    storage::{StoredProfile, config_hash},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

pub const PROFILE_EXPORT_FORMAT: &str = "hoststamp-profile-v1";

#[derive(Debug, Serialize, Deserialize)]
pub struct ProfilesResponse {
    pub profiles: Vec<ProfileResponse>,
}

#[derive(Debug, Serialize)]
pub struct ProfileEnvelope {
    pub profile: ProfileResponse,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileResponse {
    pub id: String,
    pub slug: String,
    pub access: ProfileAccess,
    pub last_atomic_value: i64,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub replaced_at_ms: Option<i64>,
    pub replaced_by_id: Option<String>,
    pub config_hash: String,
    pub config: ProfileConfig,
}

impl From<StoredProfile> for ProfileResponse {
    fn from(profile: StoredProfile) -> Self {
        Self {
            id: profile.id.to_string(),
            slug: profile.slug.as_str().to_owned(),
            access: profile.access,
            last_atomic_value: profile.last_atomic_value,
            created_at_ms: profile.created_at_ms,
            updated_at_ms: profile.updated_at_ms,
            replaced_at_ms: profile.replaced_at_ms,
            replaced_by_id: profile.replaced_by_id.map(|id| id.to_string()),
            config_hash: hex_string(&profile.config_hash),
            config: profile.config,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ProfileExport {
    pub format: &'static str,
    pub id: String,
    pub slug: String,
    pub access: ProfileAccess,
    pub last_atomic_value: i64,
    pub config_hash: String,
    pub config: ProfileConfig,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportProfileRequest {
    pub format: String,
    pub id: String,
    pub slug: String,
    pub access: ProfileAccess,
    pub last_atomic_value: i64,
    pub config_hash: String,
    pub config: ProfileConfig,
    pub confirmation: Option<AdminConfirmation>,
}

pub struct ValidatedImportProfile {
    pub id: Uuid,
    pub slug: ProfileSlug,
}

pub fn validate_import_profile_request(
    request: &ImportProfileRequest,
) -> Result<ValidatedImportProfile, String> {
    if request.format != PROFILE_EXPORT_FORMAT {
        return Err(format!(
            "profile import format must be {PROFILE_EXPORT_FORMAT:?}"
        ));
    }
    let id = Uuid::parse_str(&request.id)
        .map_err(|error| format!("profile import id is invalid: {error}"))?;
    let slug = request.slug.parse()?;
    if request.last_atomic_value < 0 {
        return Err("profile import last_atomic_value must be at least 0".to_owned());
    }
    let options = request.config.to_generate_options(generator::DEFAULT_COUNT);
    generator::validate_generate_options(&options).map_err(|error| error.to_string())?;
    let expected_config_hash =
        hex_string(&config_hash(&request.config).map_err(|error| error.to_string())?);
    if request.config_hash != expected_config_hash {
        return Err("profile import config_hash does not match config".to_owned());
    }
    if !request.config.uses_current_generation_contract() {
        return Err(
            "profile import config was created with a generation engine, dictionary/blocklist versions, or resolved word pools that do not match this binary"
                .to_owned(),
        );
    }

    Ok(ValidatedImportProfile { id, slug })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateProfileRequest {
    pub slug: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CloneProfileRequest {
    pub target_slug: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateProfileAccessRequest {
    pub access: ProfileAccess,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteProfileRequest {
    pub confirmation: AdminConfirmation,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResetAtomicValueRequest {
    pub atomic_value: i64,
    pub confirmation: AdminConfirmation,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateProfileConfigRequest {
    pub word1_enabled: Option<bool>,
    pub word1_lengths: Option<Value>,
    pub word1_categories: Option<Vec<String>>,
    pub word2_enabled: Option<bool>,
    pub word2_lengths: Option<Value>,
    pub word2_categories: Option<Vec<String>>,
    pub suffix_enabled: Option<bool>,
    pub suffix_min_length: Option<usize>,
    pub confirmation: Option<AdminConfirmation>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdminConfirmation {
    pub profile: String,
    pub action: String,
}

pub(crate) async fn admin_list_profiles(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ProfilesResponse>, Response> {
    authorize_admin_request(&headers, &state.auth)?;
    let store = admin_store(&state)?;
    let store = store.lock().await;
    let profiles = store
        .list_profiles()
        .map_err(admin_internal_response)?
        .into_iter()
        .map(Into::into)
        .collect();

    Ok(Json(ProfilesResponse { profiles }))
}

pub(crate) async fn admin_show_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
) -> Result<Json<ProfileEnvelope>, Response> {
    let slug = parse_slug(&slug)?;
    authorize_admin_request(&headers, &state.auth)?;
    let store = admin_store(&state)?;
    let store = store.lock().await;
    let profile = store
        .load_profile(&slug)
        .map_err(admin_bad_request_response)?;

    Ok(Json(ProfileEnvelope {
        profile: profile.into(),
    }))
}

pub(crate) async fn admin_profile_history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
) -> Result<Json<ProfilesResponse>, Response> {
    let slug = parse_slug(&slug)?;
    authorize_admin_request(&headers, &state.auth)?;
    let store = admin_store(&state)?;
    let store = store.lock().await;
    let profiles = store
        .list_profile_history(&slug)
        .map_err(admin_internal_response)?;
    if profiles.is_empty() {
        return Err(admin_bad_request_response(format!(
            "profile {:?} does not exist",
            slug.as_str()
        )));
    }
    let profiles = profiles.into_iter().map(Into::into).collect();

    Ok(Json(ProfilesResponse { profiles }))
}

pub(crate) async fn admin_create_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<CreateProfileRequest>,
) -> Result<(StatusCode, Json<ProfileEnvelope>), Response> {
    let slug = parse_slug(&request.slug)?;
    authorize_admin_request(&headers, &state.auth)?;
    let store = admin_store(&state)?;
    let mut store = store.lock().await;
    let profile = store
        .create_profile(&slug, &ProfileConfig::default())
        .map_err(admin_bad_request_response)?;
    record_api_profile_event(
        &mut store,
        "profile.create",
        &profile,
        serde_json::json!({ "access": profile.access.to_string() }),
    );

    Ok((
        StatusCode::CREATED,
        Json(ProfileEnvelope {
            profile: profile.into(),
        }),
    ))
}

pub(crate) async fn admin_clone_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Json(request): Json<CloneProfileRequest>,
) -> Result<(StatusCode, Json<ProfileEnvelope>), Response> {
    let source_slug = parse_slug(&slug)?;
    let target_slug = parse_slug(&request.target_slug)?;
    authorize_admin_request(&headers, &state.auth)?;
    let store = admin_store(&state)?;
    let mut store = store.lock().await;
    let source = store
        .load_profile(&source_slug)
        .map_err(admin_bad_request_response)?;
    let profile = store
        .clone_profile(&source_slug, &target_slug)
        .map_err(admin_bad_request_response)?;
    record_api_profile_event(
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

    Ok((
        StatusCode::CREATED,
        Json(ProfileEnvelope {
            profile: profile.into(),
        }),
    ))
}

pub(crate) async fn admin_export_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
) -> Result<Json<ProfileExport>, Response> {
    let slug = parse_slug(&slug)?;
    authorize_admin_request(&headers, &state.auth)?;
    let store = admin_store(&state)?;
    let mut store = store.lock().await;
    let profile = store
        .load_profile(&slug)
        .map_err(admin_bad_request_response)?;
    record_api_profile_event(
        &mut store,
        "profile.export",
        &profile,
        serde_json::json!({ "last_atomic_value": profile.last_atomic_value }),
    );

    Ok(Json(ProfileExport {
        format: PROFILE_EXPORT_FORMAT,
        id: profile.id.to_string(),
        slug: profile.slug.as_str().to_owned(),
        access: profile.access,
        last_atomic_value: profile.last_atomic_value,
        config_hash: hex_string(&profile.config_hash),
        config: profile.config,
    }))
}

pub(crate) async fn admin_import_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<ImportProfileRequest>,
) -> Result<(StatusCode, Json<ProfileEnvelope>), Response> {
    authorize_admin_request(&headers, &state.auth)?;
    let validated =
        validate_import_profile_request(&request).map_err(admin_bad_request_response)?;
    let id = validated.id;
    let slug = validated.slug;

    let store = admin_store(&state)?;
    let mut store = store.lock().await;
    let existing = store.load_profile(&slug).ok();
    if existing.as_ref().is_some_and(|profile| {
        profile.id != id
            || profile.access != request.access
            || profile.config != request.config
            || profile.last_atomic_value != request.last_atomic_value
    }) {
        let confirmation = request.confirmation.as_ref().ok_or_else(|| {
            AdminError::BadRequest("profile import replacement requires confirmation".to_owned())
        })?;
        confirm_admin_action(confirmation, &slug, "replace")?;
    }
    let status = if existing.is_some() {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    let replaced_profile_id = existing.as_ref().map(|profile| profile.id.to_string());
    let profile = store
        .import_profile(
            &slug,
            id,
            request.access,
            &request.config,
            request.last_atomic_value,
        )
        .map_err(admin_bad_request_response)?;
    record_api_profile_event(
        &mut store,
        "profile.import",
        &profile,
        serde_json::json!({
            "replaced_profile_id": replaced_profile_id,
            "last_atomic_value": profile.last_atomic_value,
        }),
    );

    Ok((
        status,
        Json(ProfileEnvelope {
            profile: profile.into(),
        }),
    ))
}

pub(crate) async fn admin_delete_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Json(request): Json<DeleteProfileRequest>,
) -> Result<StatusCode, Response> {
    let slug = parse_slug(&slug)?;
    authorize_admin_request(&headers, &state.auth)?;
    confirm_admin_action(&request.confirmation, &slug, "delete")?;
    let store = admin_store(&state)?;
    let mut store = store.lock().await;
    let profile = store
        .load_profile(&slug)
        .map_err(admin_bad_request_response)?;
    store
        .delete_profile(&slug)
        .map_err(admin_bad_request_response)?;
    record_api_profile_event(
        &mut store,
        "profile.delete",
        &profile,
        serde_json::json!({ "last_atomic_value": profile.last_atomic_value }),
    );

    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn admin_update_profile_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Json(request): Json<UpdateProfileConfigRequest>,
) -> Result<Json<ProfileEnvelope>, Response> {
    let slug = parse_slug(&slug)?;
    authorize_admin_request(&headers, &state.auth)?;
    let store = admin_store(&state)?;
    let mut store = store.lock().await;
    let profile = store
        .load_profile(&slug)
        .map_err(admin_bad_request_response)?;
    let desired_config = request.apply(profile.config.clone())?;
    let options = desired_config.to_generate_options(generator::DEFAULT_COUNT);
    generator::validate_generate_options(&options).map_err(admin_bad_request_response)?;

    if desired_config == profile.config {
        return Ok(Json(ProfileEnvelope {
            profile: profile.into(),
        }));
    }

    let confirmation = request.confirmation.as_ref().ok_or_else(|| {
        AdminError::BadRequest("profile config replacement requires confirmation".to_owned())
    })?;
    confirm_admin_action(confirmation, &slug, "replace")?;
    let previous_profile = profile;
    let profile = store
        .replace_profile_config(&slug, &desired_config)
        .map_err(admin_bad_request_response)?;
    record_api_profile_event(
        &mut store,
        "profile.config.replace",
        &profile,
        serde_json::json!({
            "previous_profile_id": previous_profile.id.to_string(),
            "previous_config_hash": hex_string(&previous_profile.config_hash),
            "config_hash": hex_string(&profile.config_hash),
        }),
    );

    Ok(Json(ProfileEnvelope {
        profile: profile.into(),
    }))
}

pub(crate) async fn admin_update_profile_access(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Json(request): Json<UpdateProfileAccessRequest>,
) -> Result<Json<ProfileEnvelope>, Response> {
    let slug = parse_slug(&slug)?;
    authorize_admin_request(&headers, &state.auth)?;
    let store = admin_store(&state)?;
    let mut store = store.lock().await;
    let profile = store
        .set_profile_access(&slug, request.access)
        .map_err(admin_bad_request_response)?;
    record_api_profile_event(
        &mut store,
        "profile.access.set",
        &profile,
        serde_json::json!({ "access": profile.access.to_string() }),
    );

    Ok(Json(ProfileEnvelope {
        profile: profile.into(),
    }))
}

pub(crate) async fn admin_reset_atomic_value(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Json(request): Json<ResetAtomicValueRequest>,
) -> Result<Json<ProfileEnvelope>, Response> {
    let slug = parse_slug(&slug)?;
    if request.atomic_value < 0 {
        return Err(admin_bad_request_response(
            "atomic value must be at least 0",
        ));
    }
    authorize_admin_request(&headers, &state.auth)?;
    confirm_admin_action(&request.confirmation, &slug, "reset")?;
    let store = admin_store(&state)?;
    let mut store = store.lock().await;
    let profile = store
        .reset_atomic_value(&slug, request.atomic_value)
        .map_err(admin_bad_request_response)?;
    record_api_profile_event(
        &mut store,
        "profile.atomic.reset",
        &profile,
        serde_json::json!({ "atomic_value": request.atomic_value }),
    );

    Ok(Json(ProfileEnvelope {
        profile: profile.into(),
    }))
}

impl UpdateProfileConfigRequest {
    fn apply(&self, config: ProfileConfig) -> Result<ProfileConfig, AdminError> {
        if self.is_empty() {
            return Err(AdminError::BadRequest(
                "profile config update requires at least one setting".to_owned(),
            ));
        }

        let mut options = config.to_generate_options(generator::DEFAULT_COUNT);
        if let Some(enabled) = self.word1_enabled {
            options.word1_enabled = enabled;
        }
        if let Some(value) = &self.word1_lengths {
            options.word1_lengths = parse_lengths_value(value)?;
        }
        if let Some(categories) = &self.word1_categories {
            options.word1_categories = categories.clone();
        }
        if let Some(enabled) = self.word2_enabled {
            options.word2_enabled = enabled;
        }
        if let Some(value) = &self.word2_lengths {
            options.word2_lengths = parse_lengths_value(value)?;
        }
        if let Some(categories) = &self.word2_categories {
            options.word2_categories = categories.clone();
        }
        if let Some(enabled) = self.suffix_enabled {
            options.suffix_enabled = enabled;
        }
        if let Some(min_length) = self.suffix_min_length {
            options.suffix_min_length = min_length;
        }

        ProfileConfig::try_from_options(&options)
            .map_err(|error| AdminError::BadRequest(error.to_string()))
    }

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
}

fn parse_lengths_value(value: &Value) -> Result<Option<Vec<usize>>, AdminError> {
    match value {
        Value::Null => Ok(None),
        Value::String(value) => generator::parse_lengths(value)
            .map_err(|error| AdminError::BadRequest(error.to_string())),
        Value::Array(values) => {
            let mut lengths = Vec::with_capacity(values.len());
            for value in values {
                let length = value.as_u64().ok_or_else(|| {
                    AdminError::BadRequest("length values must be positive integers".to_owned())
                })?;
                if length == 0 {
                    return Err(AdminError::BadRequest(
                        "length must be at least 1".to_owned(),
                    ));
                }
                let length = usize::try_from(length).map_err(|_| {
                    AdminError::BadRequest("length value does not fit on this platform".to_owned())
                })?;
                lengths.push(length);
            }
            if lengths.is_empty() {
                return Err(AdminError::BadRequest(
                    "length list must not be empty (use null or \"any\" for no length filter)"
                        .to_owned(),
                ));
            }
            Ok(Some(lengths))
        }
        _ => Err(AdminError::BadRequest(
            "lengths must be null, \"any\", a comma-separated string, or an integer array"
                .to_owned(),
        )),
    }
}

pub(crate) fn parse_slug(value: &str) -> Result<ProfileSlug, AdminError> {
    value
        .parse()
        .map_err(|error: String| AdminError::BadRequest(error))
}

fn confirm_admin_action(
    confirmation: &AdminConfirmation,
    slug: &ProfileSlug,
    action: &str,
) -> Result<(), AdminError> {
    if confirmation.profile.trim() != slug.as_str() || confirmation.action.trim() != action {
        return Err(AdminError::BadRequest(format!(
            "confirmation must include profile {:?} and action {:?}",
            slug.as_str(),
            action
        )));
    }
    Ok(())
}

fn hex_string(bytes: &[u8]) -> String {
    let mut value = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(value, "{byte:02x}");
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_lengths_value_accepts_supported_shapes() {
        assert_eq!(
            parse_lengths_value(&Value::Null).unwrap_or_else(|_| panic!("null")),
            None
        );
        assert_eq!(
            parse_lengths_value(&Value::String("4,5".to_owned()))
                .unwrap_or_else(|_| panic!("string")),
            Some(vec![4, 5])
        );
        assert_eq!(
            parse_lengths_value(&serde_json::json!([4, 5])).unwrap_or_else(|_| panic!("array")),
            Some(vec![4, 5])
        );
    }

    #[test]
    fn parse_lengths_value_rejects_invalid_shapes() {
        let non_integer = parse_lengths_value(&serde_json::json!([4, "5"]))
            .expect_err("strings are invalid in arrays");
        assert!(matches!(non_integer, AdminError::BadRequest(_)));

        let zero = parse_lengths_value(&serde_json::json!([0])).expect_err("zero is invalid");
        assert!(matches!(zero, AdminError::BadRequest(_)));

        let empty = parse_lengths_value(&serde_json::json!([])).expect_err("empty is invalid");
        assert!(matches!(empty, AdminError::BadRequest(_)));

        let object = parse_lengths_value(&serde_json::json!({ "length": 4 }))
            .expect_err("objects are invalid");
        assert!(matches!(object, AdminError::BadRequest(_)));
    }

    #[test]
    fn update_profile_config_request_can_clear_word_lengths() {
        let config = UpdateProfileConfigRequest {
            word1_enabled: None,
            word1_lengths: Some(Value::Null),
            word1_categories: None,
            word2_enabled: None,
            word2_lengths: None,
            word2_categories: None,
            suffix_enabled: None,
            suffix_min_length: None,
            confirmation: None,
        }
        .apply(ProfileConfig::default())
        .unwrap_or_else(|_| panic!("profile config"));

        assert_eq!(config.word1.lengths, None);
    }
}
