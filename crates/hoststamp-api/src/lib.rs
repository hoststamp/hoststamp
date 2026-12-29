// SPDX-License-Identifier: FSL-1.1-ALv2

#![recursion_limit = "256"]
#![allow(
    clippy::result_large_err,
    reason = "Handlers return Axum responses directly to avoid boxing HTTP errors"
)]

mod auth;
mod backup;
mod error;
mod events;
mod generate;
mod lookup;
mod openapi;
mod profile;
mod profile_token;
mod serve;

pub use backup::{
    BACKUP_EXPORT_FORMAT, BackupBundle, BackupImportPreviewResponse, BackupImportResponse,
    MAX_BACKUP_REQUEST_BODY_BYTES, backup_export_payload, backup_import_snapshot,
};
pub use events::{EventResponse, EventsQuery, EventsResponse};
pub use generate::{
    CapacityQuery, GenerateFormat, GenerateQuery, GenerateResponse, GeneratedHostname, RandomQuery,
    RegenerateQuery,
};
pub use lookup::{LookupQuery, LookupResponse};
pub use openapi::{openapi_document, openapi_document_yaml};
pub use profile::{
    AdminConfirmation, CloneProfileRequest, CreateProfileRequest, DeleteProfileRequest,
    ImportProfileRequest, PROFILE_EXPORT_FORMAT, ProfileEnvelope, ProfileExport, ProfileResponse,
    ProfilesResponse, ResetAtomicValueRequest, UpdateProfileAccessRequest,
    UpdateProfileConfigRequest, ValidatedImportProfile, validate_import_profile_request,
};
pub use profile_token::{
    CreateProfileTokenRequest, CreatedProfileTokenResponse, ProfileTokenEnvelope,
    ProfileTokenResponse, ProfileTokensResponse,
};
pub use serve::{
    serve, serve_with_atomic, serve_with_atomic_and_mode, serve_with_shutdown,
    serve_with_shutdown_with_options, serve_with_shutdown_with_options_and_atomic,
};

use axum::{
    Json, Router,
    extract::DefaultBodyLimit,
    http::StatusCode,
    response::IntoResponse,
    routing::{delete, get, patch, post},
};
use backup::{admin_export_backup, admin_import_backup, admin_preview_backup_import};
use error::AdminError;
use events::admin_list_events;
use generate::{
    capacity_one, generate_method_not_allowed, generate_one, random_one, regenerate_one,
};
use hoststamp_core::{
    SERVICE_NAME, auth::ApiAuthConfig, generator::GenerateOptions, profile::ProfileSlug,
    storage::ProfileStore,
};
use lookup::lookup_one;
use openapi::{openapi_json, openapi_yaml};
use profile::{
    admin_clone_profile, admin_create_profile, admin_delete_profile, admin_export_profile,
    admin_import_profile, admin_list_profiles, admin_profile_history, admin_reset_atomic_value,
    admin_show_profile, admin_update_profile_access, admin_update_profile_config,
};
use profile_token::{
    admin_create_profile_token, admin_list_profile_tokens, admin_revoke_profile_token,
};
use serde::Serialize;
use std::sync::Arc;
use tokio::sync::Mutex;

// Without this, log lines would show the module that wrote them.
const LOG_TARGET: &str = "hoststamp_api";

pub const MAX_REQUEST_BODY_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    All,
    Api,
    Ux,
}

#[derive(Clone)]
pub struct AppState {
    generate: GenerateOptions,
    atomic: Option<AtomicContext>,
    auth: ApiAuthConfig,
}

#[derive(Clone)]
pub struct AtomicContext {
    pub store: Arc<Mutex<ProfileStore>>,
    pub profile_slug: ProfileSlug,
}

impl AtomicContext {
    pub fn new(store: ProfileStore, profile_slug: ProfileSlug) -> Self {
        Self {
            store: Arc::new(Mutex::new(store)),
            profile_slug,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Health {
    pub status: &'static str,
    pub service: &'static str,
}

pub fn app(generate_options: GenerateOptions) -> Router {
    app_with_atomic(generate_options, None)
}

pub fn app_with_atomic(generate_options: GenerateOptions, atomic: Option<AtomicContext>) -> Router {
    app_with_auth(generate_options, atomic, ApiAuthConfig::default())
}

pub fn app_with_auth(
    generate_options: GenerateOptions,
    atomic: Option<AtomicContext>,
    auth: ApiAuthConfig,
) -> Router {
    app_with_mode(generate_options, atomic, auth, AppMode::All)
}

pub fn app_with_mode(
    generate_options: GenerateOptions,
    atomic: Option<AtomicContext>,
    auth: ApiAuthConfig,
    mode: AppMode,
) -> Router {
    let mut router = Router::new().route("/healthz", get(healthz));
    if matches!(mode, AppMode::All | AppMode::Ux) {
        router = router
            .route("/", get(hoststamp_ux::index))
            .route("/assets/app.css", get(hoststamp_ux::stylesheet))
            .route(
                "/assets/profile-health.js",
                get(hoststamp_ux::profile_health_script),
            )
            .route("/assets/app.js", get(hoststamp_ux::script));
        #[cfg(debug_assertions)]
        {
            router = router
                .route(
                    "/assets/dev-reload.js",
                    get(hoststamp_ux::dev_reload_script),
                )
                .route("/assets/dev-version", get(hoststamp_ux::dev_version));
        }
    }
    if matches!(mode, AppMode::All | AppMode::Api) {
        router = router
            .route("/api/health", get(healthz))
            .route("/api/openapi.json", get(openapi_json))
            .route("/api/openapi.yaml", get(openapi_yaml))
            .route("/api/openapi.yml", get(openapi_yaml))
            .route(
                "/api/generate",
                post(generate_one).get(generate_method_not_allowed),
            )
            .route("/api/capacity", get(capacity_one))
            .route("/api/regenerate", get(regenerate_one))
            .route("/api/lookup", get(lookup_one))
            .route("/api/random", get(random_one))
            .route("/api/events", get(admin_list_events))
            .route("/api/backup/export", get(admin_export_backup))
            .route(
                "/api/backup/import/preview",
                post(admin_preview_backup_import),
            )
            .route("/api/backup/import", post(admin_import_backup))
            .route(
                "/api/profiles",
                get(admin_list_profiles).post(admin_create_profile),
            )
            .route(
                "/api/profiles/{slug}",
                get(admin_show_profile).delete(admin_delete_profile),
            )
            .route("/api/profiles/{slug}/history", get(admin_profile_history))
            .route("/api/profiles/{slug}/export", get(admin_export_profile))
            .route("/api/profiles/{slug}/clone", post(admin_clone_profile))
            .route("/api/profiles/import", post(admin_import_profile))
            .route(
                "/api/profiles/{slug}/config",
                patch(admin_update_profile_config),
            )
            .route(
                "/api/profiles/{slug}/access",
                patch(admin_update_profile_access),
            )
            .route(
                "/api/profiles/{slug}/tokens",
                get(admin_list_profile_tokens).post(admin_create_profile_token),
            )
            .route(
                "/api/profiles/{slug}/tokens/{token_id}",
                delete(admin_revoke_profile_token),
            )
            .route(
                "/api/profiles/{slug}/reset-atomic-value",
                post(admin_reset_atomic_value),
            );
    }

    router
        .fallback(not_found)
        .layer(DefaultBodyLimit::max(MAX_REQUEST_BODY_BYTES))
        .with_state(AppState {
            generate: generate_options,
            atomic,
            auth,
        })
}

pub fn health_payload() -> Health {
    Health {
        status: "ok",
        service: SERVICE_NAME,
    }
}

async fn healthz() -> Json<Health> {
    Json(health_payload())
}

fn admin_store(state: &AppState) -> Result<Arc<Mutex<ProfileStore>>, AdminError> {
    state
        .atomic
        .as_ref()
        .map(|atomic| Arc::clone(&atomic.store))
        .ok_or_else(|| {
            AdminError::BadRequest(
                "profile storage is required for API profile administration".to_owned(),
            )
        })
}

async fn not_found() -> impl IntoResponse {
    (StatusCode::NOT_FOUND, "not found")
}
