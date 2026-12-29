// SPDX-License-Identifier: FSL-1.1-ALv2

use anyhow::anyhow;
use axum::{
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};

pub(crate) fn admin_bad_request_response(error: impl ToString) -> Response {
    (StatusCode::BAD_REQUEST, error.to_string()).into_response()
}

pub(crate) fn admin_internal_response(error: impl Into<anyhow::Error>) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        anyhow!("profile administration error: {}", error.into()).to_string(),
    )
        .into_response()
}

fn unauthorized_response(message: &str) -> Response {
    let mut response = (StatusCode::UNAUTHORIZED, message.to_owned()).into_response();
    response
        .headers_mut()
        .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}

pub(crate) fn bad_request_response(error: impl ToString) -> Response {
    (StatusCode::BAD_REQUEST, error.to_string()).into_response()
}

pub(crate) enum GenerateError {
    BadRequest(String),
    Unauthorized(String),
    Internal(anyhow::Error),
}

pub(crate) enum AdminError {
    BadRequest(String),
    Unauthorized(&'static str),
    Unavailable(&'static str),
}

impl From<AdminError> for Response {
    fn from(error: AdminError) -> Self {
        match error {
            AdminError::BadRequest(message) => admin_bad_request_response(message),
            AdminError::Unauthorized(message) => unauthorized_response(message),
            AdminError::Unavailable(message) => {
                (StatusCode::SERVICE_UNAVAILABLE, message).into_response()
            }
        }
    }
}

pub(crate) fn generate_error_response(error: GenerateError) -> Response {
    match error {
        GenerateError::BadRequest(message) => (StatusCode::BAD_REQUEST, message).into_response(),
        GenerateError::Unauthorized(message) => {
            let mut response = (StatusCode::UNAUTHORIZED, message).into_response();
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
            response
        }
        GenerateError::Internal(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            anyhow!("profile storage error: {error}").to_string(),
        )
            .into_response(),
    }
}
