//! Serving the UI: embedded in the binary, or from a folder on disk, or handed to the Vite
//! dev server.

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderValue, Response, StatusCode, Uri};
use axum::response::{IntoResponse, Redirect};
use rust_embed::RustEmbed;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// The built UI (`ui/dist`). A release build carries the files inside the binary; a debug
/// build reads them from the folder at run time, so `npm run build` is picked up without
/// rebuilding c4d.
#[derive(RustEmbed)]
#[folder = "../../ui/dist"]
struct Embedded;

/// Where the UI comes from.
#[derive(Debug, Clone)]
pub enum UiSource {
    /// The files embedded at build time.
    Embedded,
    /// A folder on disk (`--ui-dir`).
    Dir(PathBuf),
    /// The Vite dev server (`--ui-dev`): c4d redirects the browser there.
    Dev(String),
}

fn mime_of(path: &str) -> HeaderValue {
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    HeaderValue::from_str(mime.as_ref()).unwrap_or(HeaderValue::from_static("application/octet-stream"))
}

fn file_response(path: &str, bytes: Vec<u8>) -> Response<Body> {
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime_of(path))
        .header(header::CACHE_CONTROL, cache)
        .body(Body::from(bytes))
        .unwrap()
}

fn safe_join(root: &Path, rel: &str) -> Option<PathBuf> {
    let rel = Path::new(rel);
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return None;
    }
    Some(root.join(rel))
}

async fn load(source: &UiSource, path: &str) -> Option<Vec<u8>> {
    match source {
        UiSource::Embedded => Embedded::get(path).map(|f| f.data.into_owned()),
        UiSource::Dir(root) => tokio::fs::read(safe_join(root, path)?).await.ok(),
        UiSource::Dev(_) => None,
    }
}

/// Fallback handler: every path that is not `/api/..` or `/ws`.
pub async fn serve(State(source): State<Arc<UiSource>>, uri: Uri) -> axum::response::Response {
    if let UiSource::Dev(url) = source.as_ref() {
        return Redirect::temporary(url).into_response();
    }
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") || path == "api" {
        return (StatusCode::NOT_FOUND, "no such API route").into_response();
    }
    let path = if path.is_empty() { "index.html" } else { path };
    if let Some(bytes) = load(&source, path).await {
        return file_response(path, bytes).into_response();
    }
    // A path without a file extension is a page of the single-page app.
    let looks_like_page = !path.rsplit('/').next().unwrap_or("").contains('.');
    if looks_like_page {
        if let Some(bytes) = load(&source, "index.html").await {
            return file_response("index.html", bytes).into_response();
        }
    }
    (StatusCode::NOT_FOUND, "not found").into_response()
}
