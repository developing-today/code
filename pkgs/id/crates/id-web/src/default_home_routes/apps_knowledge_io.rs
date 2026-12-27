//! Confined-file helpers for the Interchange export/import routes
//! (`/api/interchange/*`): fail-closed filename, symlink and confinement
//! checks plus the pre-flight batch writer. Extracted from
//! `apps_knowledge` so that module stays under the production-line
//! guard limit (#1411, #19013); every call site is an Interchange
//! handler in `apps_interchange`.

use std::path::Path as FsPath;

use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Value, json};

use super::apps_common::json_nosniff;

pub(crate) fn sanitize_interchange_body(body: &str) -> String {
    let mut out = body.to_owned();
    for scheme in ["javascript:", "data:", "file:"] {
        while let Some(pos) = out.to_ascii_lowercase().find(scheme) {
            let end = out[pos..]
                .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '"' | '\'' | '>'))
                .map_or(out.len(), |rel| pos + rel);
            out.replace_range(pos..end, "[blocked-url]");
        }
    }
    out
}

pub(crate) fn is_safe_single_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.contains("..")
        && name != "."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.chars().any(char::is_control)
        && !FsPath::new(name).is_absolute()
}

/// Refuse any pre-existing symlink or non-regular-file at `dir/filename`.
pub(crate) fn check_confined_write_target(
    dir: &FsPath,
    filename: &str,
) -> Result<std::path::PathBuf, &'static str> {
    if !is_safe_single_filename(filename) {
        return Err("invalid_path");
    }
    let target = dir.join(filename);
    match std::fs::symlink_metadata(&target) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err("symlink_refused");
            }
            let canon = target.canonicalize().map_err(|_err| "symlink_refused")?;
            if !canon.starts_with(dir) {
                return Err("symlink_refused");
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err("io_error"),
    }
    Ok(target)
}

/// Read a single regular (non-symlink) file strictly confined inside `dir`.
pub(crate) fn read_confined_regular_file(
    dir: &FsPath,
    filename: &str,
) -> Result<String, &'static str> {
    if !is_safe_single_filename(filename) {
        return Err("invalid_entry_path");
    }
    let target = dir.join(filename);
    let meta = std::fs::symlink_metadata(&target).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            "missing"
        } else {
            "invalid_entry_path"
        }
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("invalid_entry_path");
    }
    let canon = target.canonicalize().map_err(|_err| "invalid_entry_path")?;
    if !canon.starts_with(dir) {
        return Err("invalid_entry_path");
    }
    std::fs::read_to_string(&canon).map_err(|_err| "missing")
}

pub(crate) fn policy_is_restrictive(val: &Value) -> bool {
    !matches!(val.as_str(), Some("public" | "allow"))
}

pub(crate) fn err_resp(status: StatusCode, code: &str) -> Response {
    json_nosniff(status, json!({ "ok": false, "error": code }))
}

pub(crate) fn map_write_err(err: &str) -> (StatusCode, &'static str) {
    if matches!(err, "symlink_refused" | "invalid_path") {
        (StatusCode::BAD_REQUEST, "invalid_out_dir")
    } else {
        (StatusCode::INTERNAL_SERVER_ERROR, "io_error")
    }
}

/// Pre-flight validate every write target (including optional `_attachments/*`)
/// against symlinks and confinement before writing any file.
pub(crate) fn write_confined_batch(
    out_dir: &FsPath,
    files: &[(String, Vec<u8>)],
    att_files: &[(String, Vec<u8>)],
) -> Result<(), (StatusCode, &'static str)> {
    std::fs::create_dir_all(out_dir)
        .map_err(|_err| (StatusCode::INTERNAL_SERVER_ERROR, "io_error"))?;
    let canon_out_dir = out_dir
        .canonicalize()
        .map_err(|_err| (StatusCode::BAD_REQUEST, "invalid_out_dir"))?;

    let mut verified_files = Vec::with_capacity(files.len());
    for (filename, bytes) in files {
        let target =
            check_confined_write_target(&canon_out_dir, filename).map_err(map_write_err)?;
        verified_files.push((target, bytes.as_slice()));
    }

    let mut verified_atts = Vec::with_capacity(att_files.len());
    if !att_files.is_empty() {
        let att_dir = canon_out_dir.join("_attachments");
        match std::fs::symlink_metadata(&att_dir) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                    return Err((StatusCode::BAD_REQUEST, "invalid_out_dir"));
                }
                let canon_att_dir = att_dir
                    .canonicalize()
                    .map_err(|_err| (StatusCode::BAD_REQUEST, "invalid_out_dir"))?;
                if !canon_att_dir.starts_with(&canon_out_dir) {
                    return Err((StatusCode::BAD_REQUEST, "invalid_out_dir"));
                }
                for (att_file, bytes) in att_files {
                    let t = check_confined_write_target(&canon_att_dir, att_file)
                        .map_err(map_write_err)?;
                    verified_atts.push((t, bytes.as_slice()));
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                for (att_file, bytes) in att_files {
                    if !is_safe_single_filename(att_file) {
                        return Err((StatusCode::BAD_REQUEST, "invalid_out_dir"));
                    }
                    verified_atts.push((att_dir.join(att_file), bytes.as_slice()));
                }
            }
            Err(_) => return Err((StatusCode::INTERNAL_SERVER_ERROR, "io_error")),
        }
    }

    for (target, bytes) in verified_files {
        std::fs::write(&target, bytes)
            .map_err(|_err| (StatusCode::INTERNAL_SERVER_ERROR, "io_error"))?;
    }
    if !verified_atts.is_empty() {
        std::fs::create_dir_all(canon_out_dir.join("_attachments"))
            .map_err(|_err| (StatusCode::INTERNAL_SERVER_ERROR, "io_error"))?;
        for (target, bytes) in verified_atts {
            std::fs::write(&target, bytes)
                .map_err(|_err| (StatusCode::INTERNAL_SERVER_ERROR, "io_error"))?;
        }
    }
    Ok(())
}
