use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Multipart, Path, Query, State, multipart::MultipartError},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::from_fn_with_state,
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use metabiblos_model::{Book, new_id};
use metabiblos_parsers::Limits;
use metabiblos_renderer::{Format, Theme, preview_html, preview_style, themes};
use metabiblos_storage::Project;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;
use tokio::io::AsyncWriteExt;

use crate::{
    Preview, Shared,
    error::{ApiError, ApiResult},
    guard::guard,
    jobs::{ExportRequest, start_export, start_import},
    lock, studio,
};

const MAX_DOCUMENT: usize = 100 << 20;
const KEEP_PREVIEWS: usize = 4;

pub(crate) fn router(app: Shared) -> Router {
    let upload = Limits::default().input_bytes as usize + (1 << 20);
    Router::new()
        .route("/", get(studio::index))
        .route("/assets/{name}", get(studio::asset))
        .route("/health", get(|| async { Json(json!({"status": "ok"})) }))
        .route("/ready", get(ready))
        .route("/api/v1/imports", post(create_import).layer(DefaultBodyLimit::max(upload)))
        .route("/api/v1/jobs/{id}", get(job))
        .route("/api/v1/jobs/{id}/cancel", post(cancel_job))
        .route("/api/v1/projects", get(projects))
        .route("/api/v1/projects/{id}", get(project).delete(delete_project))
        .route(
            "/api/v1/projects/{id}/document",
            get(document).put(put_document).layer(DefaultBodyLimit::max(MAX_DOCUMENT)),
        )
        .route("/api/v1/projects/{id}/theme", put(put_theme))
        .route("/api/v1/projects/{id}/assets/{asset}", get(asset))
        .route("/api/v1/projects/{id}/preview", post(create_preview))
        .route("/api/v1/projects/{id}/exports", post(create_export))
        .route("/api/v1/previews/{id}", get(preview))
        .route("/preview-files/{id}/{file}", get(preview_asset))
        .route("/api/v1/exports/{id}/download", get(download))
        .route("/api/v1/themes", get(|| async { Json(json!({"themes": themes()})) }))
        .fallback(|| async { ApiError::not_found() })
        .method_not_allowed_fallback(|| async {
            ApiError::new(
                StatusCode::METHOD_NOT_ALLOWED,
                "METHOD_NOT_ALLOWED",
                "This method is not supported here.",
            )
        })
        .layer(from_fn_with_state(app.clone(), guard))
        .with_state(app)
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> ApiResult<T> + Send + 'static) -> ApiResult<T> {
    tokio::task::spawn_blocking(work).await.map_err(ApiError::internal)?
}

/// Strict JSON with the API's own error shape.
fn body<T: DeserializeOwned>(bytes: &[u8]) -> ApiResult<T> {
    serde_json::from_slice(bytes).map_err(|e| {
        let status = if e.is_data() { StatusCode::UNPROCESSABLE_ENTITY } else { StatusCode::BAD_REQUEST };
        ApiError::new(status, "INVALID_BODY", format!("The request could not be read: {e}"))
    })
}

fn etag(revision: &str) -> HeaderValue {
    HeaderValue::from_str(&format!("\"{revision}\"")).unwrap_or(HeaderValue::from_static("\"\""))
}

fn if_match(headers: &HeaderMap) -> ApiResult<String> {
    let value =
        headers.get(header::IF_MATCH).and_then(|v| v.to_str().ok()).map(|v| v.trim().trim_matches('"'));
    value.filter(|v| !v.is_empty() && *v != "*").map(str::to_owned).ok_or_else(|| {
        ApiError::new(StatusCode::BAD_REQUEST, "IF_MATCH_REQUIRED", "Send the loaded revision in If-Match.")
    })
}

async fn ready(State(app): State<Shared>) -> ApiResult {
    let ok = blocking(move || {
        app.library.list(1, 0)?;
        Ok(app.import.worker.is_file())
    })
    .await?;
    let status = if ok { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    Ok((status, Json(json!({"ready": ok}))).into_response())
}

async fn create_import(State(app): State<Shared>, form: Multipart) -> ApiResult {
    let job = app.jobs.start("import", None)?;
    let dir = app.library.tmp().join(&job.id);
    match receive(form, &dir).await {
        Ok(filename) => {
            let id = job.id.clone();
            start_import(app, job, dir, filename);
            Ok((StatusCode::ACCEPTED, Json(json!({"jobId": id}))).into_response())
        }
        Err(e) => {
            app.jobs.forget(&job.id);
            let _ = tokio::fs::remove_dir_all(&dir).await;
            Err(e)
        }
    }
}

/// Streams the upload to disk, counting bytes as they arrive.
async fn receive(mut form: Multipart, dir: &std::path::Path) -> ApiResult<String> {
    let limit = Limits::default().input_bytes;
    let too_large = || {
        let message = format!("The file is larger than the {} MiB limit.", limit >> 20);
        ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "INPUT_TOO_LARGE", message)
    };
    let broken = |e: MultipartError| {
        if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
            too_large()
        } else {
            ApiError::new(
                StatusCode::BAD_REQUEST,
                "INVALID_UPLOAD",
                "The upload was interrupted or malformed.",
            )
        }
    };
    while let Some(mut field) = form.next_field().await.map_err(broken)? {
        if field.name() != Some("file") {
            continue;
        }
        let name = field.file_name().unwrap_or_default();
        let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
        let name: String = name.chars().filter(|c| !c.is_control()).collect();
        // Keep the end, which holds the extension.
        let skip = name.chars().count().saturating_sub(200);
        let name: String = name.chars().skip(skip).collect();
        tokio::fs::create_dir(dir).await.map_err(ApiError::internal)?;
        let mut file = tokio::fs::File::create(dir.join("input")).await.map_err(ApiError::internal)?;
        let mut size = 0u64;
        while let Some(chunk) = field.chunk().await.map_err(broken)? {
            size += chunk.len() as u64;
            if size > limit {
                return Err(too_large());
            }
            file.write_all(&chunk).await.map_err(ApiError::internal)?;
        }
        file.flush().await.map_err(ApiError::internal)?;
        return Ok(name);
    }
    Err(ApiError::new(StatusCode::BAD_REQUEST, "INVALID_UPLOAD", "The upload has no \"file\" part."))
}

async fn job(State(app): State<Shared>, Path(id): Path<String>) -> ApiResult {
    if let Some(job) = app.jobs.get(&id) {
        return Ok(Json(job).into_response());
    }
    // Jobs from before a restart are remembered by outcome only.
    let old = blocking(move || Ok(app.library.job(&id)?)).await?;
    let error = old.error_code.map(|code| json!({"code": code, "message": old.error_message}));
    Ok(Json(json!({
        "id": old.id, "kind": old.kind, "state": old.state, "phase": "stopped", "progress": 1.0,
        "projectId": old.project_id, "diagnostics": [], "artifact": null, "error": error,
    }))
    .into_response())
}

async fn cancel_job(State(app): State<Shared>, Path(id): Path<String>) -> ApiResult {
    let job = app.jobs.cancel(&id).ok_or_else(ApiError::not_found)?;
    Ok((StatusCode::ACCEPTED, Json(job)).into_response())
}

#[derive(Deserialize)]
struct PageQuery {
    limit: Option<u32>,
    offset: Option<u32>,
}

async fn projects(State(app): State<Shared>, Query(page): Query<PageQuery>) -> ApiResult {
    let (limit, offset) = (page.limit.unwrap_or(50).clamp(1, 200), page.offset.unwrap_or(0));
    let (projects, total) = blocking(move || Ok(app.library.list(limit, offset)?)).await?;
    Ok(Json(json!({"projects": projects, "total": total, "limit": limit, "offset": offset})).into_response())
}

async fn project(State(app): State<Shared>, Path(id): Path<String>) -> ApiResult {
    let (manifest, current) = blocking(move || {
        let project = app.library.project(&id)?;
        Ok((project.manifest()?, project.current()?))
    })
    .await?;
    let tag = etag(&current.id);
    let info = json!({
        "id": manifest.id, "title": manifest.title, "revision": current.id, "theme": current.theme,
        "createdAt": manifest.created_at, "updatedAt": manifest.updated_at, "revisionCount": manifest.revisions.len(),
    });
    Ok(([(header::ETAG, tag)], Json(info)).into_response())
}

async fn delete_project(State(app): State<Shared>, Path(id): Path<String>) -> ApiResult {
    blocking(move || {
        app.library.project(&id)?;
        for path in app.jobs.detach_project(&id) {
            let _ = std::fs::remove_file(path);
        }
        lock(&app.previews).clear();
        Ok(app.library.delete(&id)?)
    })
    .await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn document(State(app): State<Shared>, Path(id): Path<String>) -> ApiResult {
    let (revision, book) = blocking(move || {
        let project = app.library.project(&id)?;
        let current = project.current()?;
        let book = project.document(&current)?;
        Ok((current.id, book))
    })
    .await?;
    Ok(([(header::ETAG, etag(&revision))], Json(book)).into_response())
}

async fn commit(
    app: Shared,
    id: String,
    headers: &HeaderMap,
    work: impl FnOnce(&Project, &str) -> ApiResult<String> + Send + 'static,
) -> ApiResult {
    let expected = if_match(headers)?;
    let revision = blocking(move || {
        let project = app.library.project(&id)?;
        let revision = work(&project, &expected)?;
        app.library.index(&project)?;
        Ok(revision)
    })
    .await?;
    Ok(([(header::ETAG, etag(&revision))], Json(json!({"revision": revision}))).into_response())
}

async fn put_document(
    State(app): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
    bytes: Bytes,
) -> ApiResult {
    commit(app, id, &headers, move |project, expected| {
        let book: Book = body(&bytes)?;
        Ok(project.commit(expected, Some(&book), None, "Edited")?.id)
    })
    .await
}

async fn put_theme(
    State(app): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
    bytes: Bytes,
) -> ApiResult {
    commit(app, id, &headers, move |project, expected| {
        let theme: Theme = body(&bytes)?;
        theme.validate()?;
        Ok(project.commit(expected, None, Some(&theme), "Theme changed")?.id)
    })
    .await
}

async fn asset(State(app): State<Shared>, Path((id, asset)): Path<(String, String)>) -> ApiResult {
    let (mime, bytes) = blocking(move || {
        let project = app.library.project(&id)?;
        let book = project.document(&project.current()?)?;
        let asset = book.assets.iter().find(|a| a.id == asset).ok_or_else(ApiError::not_found)?;
        Ok((asset.mime.clone(), project.read_asset(asset).map_err(ApiError::internal)?))
    })
    .await?;
    let headers = [
        (header::CONTENT_TYPE, mime),
        (header::CACHE_CONTROL, "private, max-age=31536000, immutable".into()),
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox".into()),
    ];
    Ok((headers, bytes).into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PreviewBody {
    theme: Option<Theme>,
    /// Return only the stylesheet, for a preview that is already open.
    #[serde(default)]
    style_only: bool,
}

async fn create_preview(State(app): State<Shared>, Path(id): Path<String>, bytes: Bytes) -> ApiResult {
    let options: PreviewBody = body(&bytes)?;
    if let (true, Some(theme)) = (options.style_only, &options.theme) {
        let (css, body_class) = preview_style(theme)?;
        return Ok(Json(json!({"css": css, "bodyClass": body_class})).into_response());
    }
    let (preview, revision) = blocking(move || {
        let project = app.library.project(&id)?;
        let current = project.current()?;
        let book = project.document(&current)?;
        let theme = options.theme.as_ref().unwrap_or(&current.theme);
        let key = new_id();
        let html = preview_html(&book, theme, &|a| {
            format!("/preview-files/{key}/{}", a.path.trim_start_matches("assets/"))
        })?;
        let mut previews = lock(&app.previews);
        previews.push_back(Preview { id: key.clone(), project: id.clone(), html, assets: book.assets });
        while previews.len() > KEEP_PREVIEWS {
            previews.pop_front();
        }
        Ok((key, current.id))
    })
    .await?;
    Ok(Json(json!({"url": format!("/api/v1/previews/{preview}"), "revision": revision})).into_response())
}

/// The sandbox gives the page an origin of its own, so it cannot reach the Studio or the API even
/// if the renderer had a flaw. The document's own policy still limits scripts by hash.
async fn preview(State(app): State<Shared>, Path(id): Path<String>) -> ApiResult {
    let html = lock(&app.previews).iter().find(|p| p.id == id).map(|p| p.html.clone());
    let html = html.ok_or_else(ApiError::not_found)?;
    let headers = [
        (header::CONTENT_TYPE, "text/html; charset=utf-8"),
        (
            header::CONTENT_SECURITY_POLICY,
            "sandbox allow-scripts; default-src 'none'; img-src 'self' data:; style-src 'unsafe-inline'; \
             script-src 'unsafe-inline'; frame-ancestors 'self'",
        ),
    ];
    Ok((headers, html).into_response())
}

/// Pictures for an open preview. The sandboxed page cannot send the session cookie, so the preview's
/// unguessable ID stands in for it and gives access to this book's pictures only.
async fn preview_asset(State(app): State<Shared>, Path((id, file)): Path<(String, String)>) -> ApiResult {
    let found = lock(&app.previews).iter().find(|p| p.id == id).and_then(|p| {
        let asset = p.assets.iter().find(|a| a.path.strip_prefix("assets/") == Some(file.as_str()))?;
        Some((p.project.clone(), asset.clone()))
    });
    let (project, asset) = found.ok_or_else(ApiError::not_found)?;
    let mime = asset.mime.clone();
    let bytes =
        blocking(move || app.library.project(&project)?.read_asset(&asset).map_err(ApiError::internal))
            .await?;
    let headers = [
        (header::CONTENT_TYPE, mime),
        (header::CACHE_CONTROL, "private, max-age=3600".into()),
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox".into()),
        (header::HeaderName::from_static("cross-origin-resource-policy"), "cross-origin".into()),
    ];
    Ok((headers, bytes).into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ExportBody {
    format: Format,
    revision: Option<String>,
    theme: Option<Theme>,
}

async fn create_export(State(app): State<Shared>, Path(id): Path<String>, bytes: Bytes) -> ApiResult {
    let options: ExportBody = body(&bytes)?;
    if let Some(theme) = &options.theme {
        theme.validate()?;
    }
    let (library, project) = (app.clone(), id.clone());
    let revision = blocking(move || {
        let project = library.library.project(&project)?;
        Ok(match options.revision {
            Some(r) => project.revision(&r)?.id,
            None => project.current()?.id,
        })
    })
    .await?;
    let job = app.jobs.start("export", Some(id.clone()))?;
    let job_id = job.id.clone();
    let request = ExportRequest { project: id, revision, format: options.format, theme: options.theme };
    start_export(app, job, request);
    Ok((StatusCode::ACCEPTED, Json(json!({"jobId": job_id}))).into_response())
}

async fn download(State(app): State<Shared>, Path(id): Path<String>) -> ApiResult<Response> {
    let artifact = app.jobs.get(&id).and_then(|j| j.artifact).ok_or_else(ApiError::not_found)?;
    let bytes = tokio::fs::read(&artifact.path).await.map_err(|_| ApiError::not_found())?;
    let headers = [
        // Never text/html: an export must not run on the Studio's origin.
        (header::CONTENT_TYPE, "application/octet-stream".to_owned()),
        (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{}\"", artifact.filename)),
    ];
    Ok((headers, bytes).into_response())
}
