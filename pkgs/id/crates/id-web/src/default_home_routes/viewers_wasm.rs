//! Real disk-compiled Web ABI v1 `.wasm` asset delivery for the default
//! home's `/static/{file}` and `/apps/{file}` routes, split out of
//! `viewers_media.rs` to keep it under the F11.10 production-line limit
//! (#1411).

use std::path::PathBuf;

use axum::extract::Path;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::json;

use super::apps_common::json_nosniff;

// =============================================================================
// Real Disk-Compiled Web ABI v1 `.wasm` Asset Delivery
// =============================================================================

fn is_valid_wasm_app_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 64
        && !slug.contains("..")
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn read_valid_wasm_file(path: &std::path::Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    bytes
        .starts_with(&[0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00])
        .then_some(bytes)
}

fn find_disk_web_wasm(app: &str) -> Option<Vec<u8>> {
    // If `ID_APPS_DIR` is explicitly set (non-empty), search ONLY inside it
    // (canonicalized confinement) and fail closed with 404 when missing.
    if let Some(dir) = std::env::var_os("ID_APPS_DIR").filter(|v| !v.is_empty()) {
        let base = PathBuf::from(dir);
        let base_real = std::fs::canonicalize(&base).ok()?;
        let scoped = [
            base_real
                .join(app)
                .join("web")
                .join(format!("{app}-web.wasm")),
            base_real.join(format!("{app}-web.wasm")),
        ];
        for cand in scoped {
            if let Ok(cand_real) = std::fs::canonicalize(&cand)
                && cand_real.starts_with(&base_real)
                && cand_real.is_file()
                && let Some(bytes) = read_valid_wasm_file(&cand_real)
            {
                return Some(bytes);
            }
        }
        return None;
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    let filename = format!("{app}-web.wasm");

    // 1. Relative to current working directory (repo root or `pkgs/id`)
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(
            cwd.join("pkgs")
                .join("id")
                .join("apps")
                .join(app)
                .join("web")
                .join(&filename),
        );
        candidates.push(cwd.join("apps").join(app).join("web").join(&filename));
        candidates.push(
            cwd.join("pkgs")
                .join("id")
                .join("examples")
                .join("roc-web-wasm")
                .join("web")
                .join("apps")
                .join(&filename),
        );
        candidates.push(
            cwd.join("examples")
                .join("roc-web-wasm")
                .join("web")
                .join("apps")
                .join(&filename),
        );
    }

    // 2. Relative to current executable ancestors (works when `id serve` runs from `/tmp/...`)
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1).take(5) {
            candidates.push(ancestor.join("apps").join(app).join("web").join(&filename));
            candidates.push(
                ancestor
                    .join("pkgs")
                    .join("id")
                    .join("apps")
                    .join(app)
                    .join("web")
                    .join(&filename),
            );
            candidates.push(
                ancestor
                    .join("examples")
                    .join("roc-web-wasm")
                    .join("web")
                    .join("apps")
                    .join(&filename),
            );
        }
    }

    // 3. Compile-time `CARGO_MANIFEST_DIR` fallback (`.../pkgs/id/crates/id-web` -> `.../pkgs/id`)
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(pkgs_id_dir) = manifest_dir.parent().and_then(|p| p.parent()) {
        candidates.push(
            pkgs_id_dir
                .join("apps")
                .join(app)
                .join("web")
                .join(&filename),
        );
        candidates.push(
            pkgs_id_dir
                .join("examples")
                .join("roc-web-wasm")
                .join("web")
                .join("apps")
                .join(&filename),
        );
    }

    for path in candidates {
        if let Some(bytes) = read_valid_wasm_file(&path) {
            return Some(bytes);
        }
    }
    None
}

fn serve_web_wasm_file(file: &str) -> Response {
    let Some(raw_app) = file.strip_suffix("-web.wasm") else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "not_found" }),
        );
    };
    if !is_valid_wasm_app_slug(raw_app) {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "invalid_wasm_slug" }),
        );
    }
    let Some(bytes) = find_disk_web_wasm(raw_app) else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "wasm_not_found" }),
        );
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/wasm"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response()
}

pub(super) async fn static_wasm_file_handler(Path(file): Path<String>) -> Response {
    serve_web_wasm_file(&file)
}

pub(super) async fn apps_wasm_file_handler(Path(file): Path<String>) -> Response {
    serve_web_wasm_file(&file)
}
