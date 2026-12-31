use axum::{
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::{App, Shared, error::ApiError};

/// Sent by the Studio on every change. Browsers do not let other sites add it without a CORS
/// preflight, which this server never grants.
pub(crate) const CSRF_HEADER: &str = "x-metabiblos";

pub(crate) const STUDIO_CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; \
connect-src 'self'; frame-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'";

impl App {
    pub fn cookie_name(&self) -> String {
        // Cookies ignore ports, so two local servers would otherwise overwrite each other's.
        format!("mbb_{}", self.port)
    }

    pub fn is_token(&self, candidate: &str) -> bool {
        // Comparing digests keeps timing independent of how much of the token matched.
        metabiblos_model::sha256_hex(candidate.as_bytes())
            == metabiblos_model::sha256_hex(self.token.as_bytes())
    }

    pub fn has_session(&self, headers: &HeaderMap) -> bool {
        let name = self.cookie_name();
        headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(';'))
            .filter_map(|c| c.trim().split_once('='))
            .any(|(n, v)| n == name && self.is_token(v))
    }

    /// Only loopback names count, which defeats DNS rebinding.
    fn is_own_host(&self, host: &str) -> bool {
        ["127.0.0.1", "localhost", "[::1]"].iter().any(|h| {
            host.strip_prefix(h).is_some_and(|rest| {
                rest.strip_prefix(':')
                    .map_or(self.port == 80 && rest.is_empty(), |p| p == self.port.to_string())
            })
        })
    }
}

fn check(app: &App, request: &Request) -> Result<(), ApiError> {
    let denied = |m| ApiError::new(StatusCode::FORBIDDEN, "ORIGIN_DENIED", m);
    let headers = request.headers();
    let text = |name| headers.get(name).map(|v| v.to_str().unwrap_or("?"));
    if !text(header::HOST).is_some_and(|h| app.is_own_host(h)) {
        return Err(denied("Open the Studio through its 127.0.0.1 address."));
    }
    if let Some(origin) = text(header::ORIGIN)
        && !origin.strip_prefix("http://").is_some_and(|h| app.is_own_host(h))
    {
        return Err(denied("Requests from other sites are not allowed."));
    }
    if request.uri().path().starts_with("/api/") {
        if !app.has_session(headers) {
            return Err(ApiError::new(
                StatusCode::UNAUTHORIZED,
                "UNAUTHENTICATED",
                "Open the link that METABIBLOS printed when it started.",
            ));
        }
        if !matches!(*request.method(), Method::GET | Method::HEAD) && !headers.contains_key(CSRF_HEADER) {
            return Err(denied("The request is missing the Studio header."));
        }
    }
    Ok(())
}

pub(crate) async fn guard(State(app): State<Shared>, request: Request, next: Next) -> Response {
    let started = std::time::Instant::now();
    let (method, path) = (request.method().clone(), request.uri().path().to_owned());
    let mut response = match check(&app, &request) {
        Ok(()) => next.run(request).await,
        Err(e) => e.into_response(),
    };
    let headers = response.headers_mut();
    for (name, value) in [
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        ("cross-origin-opener-policy", "same-origin"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    // Pictures of a sandboxed preview are requested from an origin of its own.
    headers.entry("cross-origin-resource-policy").or_insert(HeaderValue::from_static("same-origin"));
    headers.entry(header::CONTENT_SECURITY_POLICY).or_insert(HeaderValue::from_static(STUDIO_CSP));
    headers.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
    // Paths hold only opaque IDs. The query is left out because the launch link carries the token.
    if path.starts_with("/api/") {
        eprintln!(
            "{}",
            serde_json::json!({
                "level": "info", "method": method.as_str(), "path": path,
                "status": response.status().as_u16(), "ms": started.elapsed().as_millis() as u64,
            })
        );
    }
    response
}
