use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
};

use crate::{Shared, error::ApiError};

#[derive(serde::Deserialize)]
pub(crate) struct Launch {
    key: Option<String>,
}

/// The launch link trades its key for a session cookie, then drops the key from the address bar.
pub(crate) async fn index(
    State(app): State<Shared>,
    Query(launch): Query<Launch>,
    headers: HeaderMap,
) -> Response {
    if launch.key.is_some_and(|k| app.is_token(&k)) {
        let cookie = format!("{}={}; Path=/; HttpOnly; SameSite=Strict", app.cookie_name(), app.token);
        return ([(header::SET_COOKIE, cookie)], Redirect::to("/")).into_response();
    }
    if !app.has_session(&headers) {
        let page = "<!DOCTYPE html><html lang=\"en\"><title>Metabiblos</title><h1>Open the launch link</h1>\
<p>This page is private to you. Use the full link that Metabiblos printed in the terminal when it started.</p></html>";
        return (StatusCode::UNAUTHORIZED, Html(page)).into_response();
    }
    match tokio::fs::read_to_string(app.studio_dir.join("index.html")).await {
        Ok(page) => Html(page).into_response(),
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            "The Studio has not been built. Run: cd apps/studio && npm ci && npm run build",
        )
            .into_response(),
    }
}

pub(crate) async fn asset(State(app): State<Shared>, Path(name): Path<String>) -> Result<Response, ApiError> {
    let plain = name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    let mime = match name.rsplit_once('.').map(|(_, e)| e) {
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        _ => return Err(ApiError::not_found()),
    };
    if !plain || name.starts_with('.') {
        return Err(ApiError::not_found());
    }
    let bytes =
        tokio::fs::read(app.studio_dir.join("assets").join(name)).await.map_err(|_| ApiError::not_found())?;
    // File names contain a content hash.
    Ok((
        [(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, max-age=31536000, immutable")],
        bytes,
    )
        .into_response())
}
