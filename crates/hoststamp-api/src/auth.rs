// SPDX-License-Identifier: FSL-1.1-ALv2

use crate::error::{AdminError, GenerateError};
use axum::http::{HeaderMap, header};
use hoststamp_core::{
    auth::{ApiAuthConfig, constant_time_eq, parse_profile_token, verify_profile_token_hash},
    profile::ProfileAccess,
    storage::{ProfileStore, StoredProfile},
};

pub(crate) fn authorize_profile_request(
    headers: &HeaderMap,
    auth: &ApiAuthConfig,
    store: &mut ProfileStore,
    profile: &StoredProfile,
) -> Result<(), GenerateError> {
    if !auth.required || profile.access == ProfileAccess::Public {
        return Ok(());
    }

    let Some(token) = bearer_token(headers) else {
        return Err(GenerateError::Unauthorized(
            "authorization bearer token is required".to_owned(),
        ));
    };

    if auth
        .admin_token
        .as_ref()
        .is_some_and(|admin_token| constant_time_eq(token, admin_token.expose()))
    {
        return Ok(());
    }

    let Some(parsed) = parse_profile_token(token) else {
        return Err(GenerateError::Unauthorized(
            "authorization bearer token is invalid".to_owned(),
        ));
    };
    let Some(hash_key) = auth.token_hash_key.as_ref() else {
        return Err(GenerateError::Unauthorized(
            "authorization bearer token is invalid".to_owned(),
        ));
    };
    let Some(record) = store
        .load_profile_token_auth(parsed.token_id)
        .map_err(GenerateError::Internal)?
    else {
        return Err(GenerateError::Unauthorized(
            "authorization bearer token is invalid".to_owned(),
        ));
    };
    if record.profile_id != profile.id {
        return Err(GenerateError::Unauthorized(
            "authorization bearer token is invalid".to_owned(),
        ));
    }
    if verify_profile_token_hash(hash_key, parsed.secret, &record.token_hash)
        .map_err(GenerateError::Internal)?
    {
        store
            .mark_profile_token_used(record.profile_id, parsed.token_id)
            .map_err(GenerateError::Internal)?;
        return Ok(());
    }

    Err(GenerateError::Unauthorized(
        "authorization bearer token is invalid".to_owned(),
    ))
}

fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let mut parts = value.split_whitespace();
    let scheme = parts.next()?;
    let token = parts.next()?;
    if parts.next().is_some() || !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    Some(token)
}

pub(crate) fn authorize_missing_profile_request(
    headers: &HeaderMap,
    auth: &ApiAuthConfig,
) -> Result<(), GenerateError> {
    if !auth.required {
        return Ok(());
    }

    let Some(token) = bearer_token(headers) else {
        return Err(GenerateError::Unauthorized(
            "authorization bearer token is required".to_owned(),
        ));
    };

    if auth
        .admin_token
        .as_ref()
        .is_some_and(|admin_token| constant_time_eq(token, admin_token.expose()))
    {
        return Ok(());
    }

    Err(GenerateError::Unauthorized(
        "authorization bearer token is invalid".to_owned(),
    ))
}

pub(crate) fn authorize_admin_generate_request(
    headers: &HeaderMap,
    auth: &ApiAuthConfig,
) -> Result<(), GenerateError> {
    let Some(admin_token) = auth.admin_token.as_ref() else {
        return Err(GenerateError::BadRequest(
            "profile_id regeneration requires a configured admin token".to_owned(),
        ));
    };

    let Some(token) = bearer_token(headers) else {
        return Err(GenerateError::Unauthorized(
            "admin authorization bearer token is required".to_owned(),
        ));
    };

    if constant_time_eq(token, admin_token.expose()) {
        return Ok(());
    }

    Err(GenerateError::Unauthorized(
        "admin authorization bearer token is invalid".to_owned(),
    ))
}

pub(crate) fn authorize_admin_request(
    headers: &HeaderMap,
    auth: &ApiAuthConfig,
) -> Result<(), AdminError> {
    let Some(admin_token) = auth.admin_token.as_ref() else {
        return Err(AdminError::Unavailable(
            "admin API requires a configured admin token",
        ));
    };

    let Some(token) = bearer_token(headers) else {
        return Err(AdminError::Unauthorized(
            "admin authorization bearer token is required",
        ));
    };

    if constant_time_eq(token, admin_token.expose()) {
        return Ok(());
    }

    Err(AdminError::Unauthorized(
        "admin authorization bearer token is invalid",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hoststamp_core::{
        auth::generate_profile_token,
        profile::{ProfileConfig, ProfileSlug},
    };

    #[test]
    fn profile_authorization_rejects_unusable_profile_tokens() {
        let mut store = ProfileStore::open(&hoststamp_core::storage::StorageUrl::Sqlite(
            ":memory:".into(),
        ))
        .unwrap_or_else(|_| panic!("store"));
        let slug = ProfileSlug::default_profile();
        let profile = store
            .load_or_seed_profile(&slug, &ProfileConfig::default())
            .unwrap_or_else(|_| panic!("profile"));
        let generated = generate_profile_token();
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            format!("Bearer {}", generated.token)
                .parse()
                .expect("header"),
        );

        let missing_hash_key = authorize_profile_request(
            &headers,
            &ApiAuthConfig {
                required: true,
                admin_token: None,
                token_hash_key: None,
            },
            &mut store,
            &profile,
        )
        .expect_err("hash key should be required");
        assert!(matches!(missing_hash_key, GenerateError::Unauthorized(_)));

        let hash_key =
            hoststamp_core::auth::SecretString::new("hash-key".to_owned()).expect("hash key");
        store
            .create_profile_token(profile.id, &generated.token_id, "deploy", [0; 32], None)
            .unwrap_or_else(|_| panic!("token"));
        let bad_secret = authorize_profile_request(
            &headers,
            &ApiAuthConfig {
                required: true,
                admin_token: None,
                token_hash_key: Some(hash_key),
            },
            &mut store,
            &profile,
        )
        .expect_err("bad secret should be rejected");
        assert!(matches!(bad_secret, GenerateError::Unauthorized(_)));
    }

    #[test]
    fn missing_profile_authorization_rejects_non_admin_tokens() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            "Bearer profile-token".parse().expect("header"),
        );
        let auth = ApiAuthConfig {
            required: true,
            admin_token: Some(
                hoststamp_core::auth::SecretString::new("admin-secret".to_owned()).expect("admin"),
            ),
            token_hash_key: None,
        };

        let error = authorize_missing_profile_request(&headers, &auth)
            .expect_err("profile token should not authorize missing profiles");

        assert!(matches!(error, GenerateError::Unauthorized(_)));
    }
}
