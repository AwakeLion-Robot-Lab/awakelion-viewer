use std::path::{Component, Path, PathBuf};

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use rust_embed::Embed;

#[derive(Embed)]
#[folder = "../viewer/dist"]
#[exclude = ".trunk-lock"]
#[exclude = ".gitkeep"]
struct EmbeddedAssets;

fn sanitize_relative_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim_start_matches('/');
    let path = Path::new(trimmed);
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => normalized.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(normalized)
}

fn is_content_hashed_asset(path: &str) -> bool {
    let Some(file_name) = Path::new(path).file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    let Some((stem, ext)) = file_name.rsplit_once('.') else {
        return false;
    };
    if !matches!(ext, "wasm" | "js" | "css") {
        return false;
    }
    let Some((_, hash)) = stem.rsplit_once('-') else {
        return false;
    };
    hash.len() >= 8 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

fn cache_control_for(path: &str) -> &'static str {
    if is_content_hashed_asset(path) {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    }
}

pub fn serve_embedded_asset(request_path: &str) -> Response {
    let relative = match sanitize_relative_path(request_path) {
        Some(path) if !path.as_os_str().is_empty() => path,
        Some(_) => PathBuf::from("index.html"),
        None => return (StatusCode::BAD_REQUEST, "invalid asset path").into_response(),
    };

    let key = relative.to_string_lossy().replace('\\', "/");
    if let Some(file) = EmbeddedAssets::get(&key) {
        return embedded_response(&key, file);
    }

    if !key.contains('.')
        && let Some(index) = EmbeddedAssets::get("index.html")
    {
        return embedded_response("index.html", index);
    }

    (StatusCode::NOT_FOUND, "404 Not Found").into_response()
}

fn embedded_response(path: &str, content: rust_embed::EmbeddedFile) -> Response {
    let mime = content.metadata.mimetype().to_string();
    (
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, cache_control_for(path).to_string()),
        ],
        content.data,
    )
        .into_response()
}
