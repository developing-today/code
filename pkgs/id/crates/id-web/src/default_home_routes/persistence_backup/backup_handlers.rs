//! Axum HTTP handlers for streaming `IDBUNDLE/2` online node backup,
//! verification, download, and atomic restore (`/api/backup/*`).

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::PoisonError;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use id_core::idbundle_v2::IDBUNDLE_V2_MEDIA_TYPE;
use id_store::instance_persistence::{DEFAULT_GAME_PERSISTENCE_FILE_NAME, GamePersistenceStore};
use id_store::node_backup::{
    NodeBackupOptions, NodeRestoreOptions, create_node_backup, restore_node_backup,
    verify_node_backup,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::default_home_routes::apps_common::{hex_encode, json_nosniff, unix_now_ms};

use super::handlers::{error_json, map_store_err, persist_namespace};
use super::{
    MAX_BACKUP_HTTP_BYTES, MAX_STORED_BACKUPS, MAX_TOTAL_BACKUP_CATALOG_BYTES, StoredBackupRecord,
};

struct ScopedTempDir(PathBuf);

impl ScopedTempDir {
    fn create(prefix: &str) -> std::io::Result<Self> {
        let mut entropy = [0_u8; 16];
        rand::fill(&mut entropy);
        let suffix = hex_encode(&entropy);
        let dir = std::env::temp_dir().join(format!("id-web-{prefix}-{suffix}"));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            builder.mode(0o700);
        }
        builder.create(&dir)?;
        Ok(Self(dir))
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for ScopedTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) fn is_valid_backup_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id != "."
        && !id.starts_with('.')
        && !id.ends_with('.')
        && !id.contains("..")
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn insert_bounded_backup(
    backups: &mut BTreeMap<String, StoredBackupRecord>,
    record: StoredBackupRecord,
) -> Option<Response> {
    let existing_len = backups
        .get(&record.backup_id)
        .map_or(0_usize, |r| r.archive_bytes.len());
    let is_new_key = !backups.contains_key(&record.backup_id);
    if is_new_key && backups.len() >= MAX_STORED_BACKUPS {
        return Some(error_json(
            StatusCode::INSUFFICIENT_STORAGE,
            "backup_catalog_full",
            format!("backup catalog reached maximum of {MAX_STORED_BACKUPS} stored backups"),
        ));
    }
    let current_total: usize = backups
        .values()
        .fold(0_usize, |acc, r| acc.saturating_add(r.archive_bytes.len()));
    let projected_total = current_total
        .saturating_sub(existing_len)
        .saturating_add(record.archive_bytes.len());
    if projected_total > MAX_TOTAL_BACKUP_CATALOG_BYTES {
        return Some(error_json(
            StatusCode::INSUFFICIENT_STORAGE,
            "backup_catalog_quota_exceeded",
            format!("backup catalog byte limit ({MAX_TOTAL_BACKUP_CATALOG_BYTES} bytes) exceeded"),
        ));
    }
    backups.insert(record.backup_id.clone(), record);
    None
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BackupCreateReq {
    backup_id: Option<String>,
}

/// `POST /api/backup/create`
pub(super) async fn api_backup_create_post(
    State(state): State<AppState>,
    body: Option<Json<BackupCreateReq>>,
) -> Response {
    let req = body.map(|Json(v)| v).unwrap_or_default();
    if let Some(id) = &req.backup_id
        && !is_valid_backup_id(id)
    {
        return error_json(
            StatusCode::BAD_REQUEST,
            "invalid_backup_id",
            "backup_id contains invalid characters",
        );
    }

    let snapshot = {
        let guard = state
            .default_home
            .routes_state()
            .persistence_backup
            .inner
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(store) = &guard.store else {
            return error_json(
                StatusCode::SERVICE_UNAVAILABLE,
                "store_unavailable",
                "persistence store unavailable",
            );
        };
        match store.export_snapshot() {
            Ok(snap) => snap,
            Err(err) => return map_store_err(&err),
        }
    };

    let work = match ScopedTempDir::create("backup-create") {
        Ok(d) => d,
        Err(err) => {
            return error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "temp_dir_failed",
                err.to_string(),
            );
        }
    };
    let data_dir = work.path().join("data");
    if let Err(err) = fs::create_dir_all(&data_dir) {
        return error_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            "io_error",
            err.to_string(),
        );
    }
    let gp_path = data_dir.join(DEFAULT_GAME_PERSISTENCE_FILE_NAME);
    match GamePersistenceStore::open(&gp_path) {
        Ok(staged_gp) => {
            if let Err(err) = staged_gp.import_snapshot(&snapshot) {
                return map_store_err(&err);
            }
        }
        Err(err) => return map_store_err(&err),
    }

    let archive_path = work.path().join("node-backup.idb2");
    let now = unix_now_ms().max(1);
    let mut opts = NodeBackupOptions::new(state.node_id.clone(), now);
    opts.backup_id = req.backup_id;

    let summary = match create_node_backup(&data_dir, &archive_path, &opts) {
        Ok(s) => s,
        Err(err) => {
            return error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "backup_create_failed",
                err.to_string(),
            );
        }
    };
    let archive_bytes = match fs::read(&archive_path) {
        Ok(b) => b,
        Err(err) => {
            return error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "backup_read_failed",
                err.to_string(),
            );
        }
    };

    let record = StoredBackupRecord {
        backup_id: summary.backup_id.clone(),
        node_id: summary.node_id.clone(),
        created_at_ms: now,
        manifest_digest: summary.manifest_digest.clone(),
        archive_blake3: summary.archive_blake3.clone(),
        entries_count: summary.entry_count,
        archive_bytes,
    };

    {
        let mut guard = state
            .default_home
            .routes_state()
            .persistence_backup
            .inner
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(resp) = insert_bounded_backup(&mut guard.backups, record) {
            return resp;
        }
    }

    if let Some(resp) = persist_namespace(&state).await {
        return resp;
    }

    json_nosniff(
        StatusCode::CREATED,
        json!({
            "ok": true,
            "backup_id": summary.backup_id,
            "node_id": summary.node_id,
            "manifest_digest": summary.manifest_digest,
            "archive_blake3": summary.archive_blake3,
            "entries_count": summary.entry_count,
            "bytes": summary.archive_bytes,
            "stores": summary.stores,
            "instances": summary.instances,
        }),
    )
}

/// `GET /api/backup/list`
pub(super) async fn api_backup_list_get(State(state): State<AppState>) -> Response {
    let guard = state
        .default_home
        .routes_state()
        .persistence_backup
        .inner
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    let items: Vec<Value> = guard
        .backups
        .values()
        .map(|b| {
            json!({
                "backup_id": b.backup_id,
                "node_id": b.node_id,
                "created_at_ms": b.created_at_ms,
                "manifest_digest": b.manifest_digest,
                "archive_blake3": b.archive_blake3,
                "entries_count": b.entries_count,
                "bytes": b.archive_bytes.len(),
            })
        })
        .collect();
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "count": items.len(),
            "backups": items,
        }),
    )
}

/// `GET /api/backup/{backup_id}/download`
pub(super) async fn api_backup_download_get(
    State(state): State<AppState>,
    Path(backup_id): Path<String>,
) -> Response {
    if !is_valid_backup_id(&backup_id) {
        return error_json(
            StatusCode::BAD_REQUEST,
            "invalid_backup_id",
            "backup_id contains unsafe path characters",
        );
    }
    let record = {
        let guard = state
            .default_home
            .routes_state()
            .persistence_backup
            .inner
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        guard.backups.get(&backup_id).cloned()
    };
    let Some(rec) = record else {
        return error_json(
            StatusCode::NOT_FOUND,
            "backup_not_found",
            format!("backup `{backup_id}` not found"),
        );
    };

    let mut resp = (StatusCode::OK, rec.archive_bytes).into_response();
    let headers = resp.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(IDBUNDLE_V2_MEDIA_TYPE),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if let Ok(val) = HeaderValue::from_str(&rec.archive_blake3) {
        headers.insert(header::HeaderName::from_static("x-id-archive-blake3"), val);
    }
    resp
}

/// `DELETE /api/backup/{backup_id}`
pub(super) async fn api_backup_delete(
    State(state): State<AppState>,
    Path(backup_id): Path<String>,
) -> Response {
    if !is_valid_backup_id(&backup_id) {
        return error_json(
            StatusCode::BAD_REQUEST,
            "invalid_backup_id",
            "backup_id contains unsafe path characters",
        );
    }
    let removed = {
        let mut guard = state
            .default_home
            .routes_state()
            .persistence_backup
            .inner
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        guard.backups.remove(&backup_id)
    };
    let Some(removed_record) = removed else {
        return error_json(
            StatusCode::NOT_FOUND,
            "backup_not_found",
            format!("backup `{backup_id}` not found"),
        );
    };
    if let Some(resp) = persist_namespace(&state).await {
        let mut guard = state
            .default_home
            .routes_state()
            .persistence_backup
            .inner
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        guard.backups.entry(backup_id).or_insert(removed_record);
        return resp;
    }
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "deleted": true,
            "backup_id": backup_id,
        }),
    )
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct VerifyQuery {
    store: Option<String>,
}

/// `POST /api/backup/verify` (optional `?store=1` to persist verified archive in hosted catalog)
pub(super) async fn api_backup_verify_post(
    State(state): State<AppState>,
    Query(query): Query<VerifyQuery>,
    body: Bytes,
) -> Response {
    if body.is_empty() || body.len() > MAX_BACKUP_HTTP_BYTES {
        return error_json(
            StatusCode::BAD_REQUEST,
            "invalid_archive_size",
            "archive payload must be non-empty and within size limit",
        );
    }

    let work = match ScopedTempDir::create("backup-verify") {
        Ok(d) => d,
        Err(err) => {
            return error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "temp_dir_failed",
                err.to_string(),
            );
        }
    };
    let archive_path = work.path().join("upload.idb2");
    if let Err(err) = fs::write(&archive_path, &body) {
        return error_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            "io_error",
            err.to_string(),
        );
    }

    let verified = match verify_node_backup(&archive_path) {
        Ok(v) => v,
        Err(err) => {
            return error_json(StatusCode::BAD_REQUEST, "backup_invalid", err.to_string());
        }
    };

    let should_store = query
        .store
        .as_deref()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if should_store {
        if !is_valid_backup_id(&verified.manifest.backup_id) {
            return error_json(
                StatusCode::BAD_REQUEST,
                "invalid_backup_id",
                "manifest backup_id contains unsafe characters",
            );
        }
        let rec = StoredBackupRecord {
            backup_id: verified.manifest.backup_id.clone(),
            node_id: verified.manifest.node_id.clone(),
            created_at_ms: verified.manifest.created_at_ms,
            manifest_digest: verified.manifest.manifest_digest.clone(),
            archive_blake3: verified.archive_blake3.clone(),
            entries_count: verified.manifest.entries.len() + 1,
            archive_bytes: body.to_vec(),
        };
        {
            let mut guard = state
                .default_home
                .routes_state()
                .persistence_backup
                .inner
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some(resp) = insert_bounded_backup(&mut guard.backups, rec) {
                return resp;
            }
        }
        if let Some(resp) = persist_namespace(&state).await {
            return resp;
        }
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "valid": true,
            "stored": should_store,
            "backup_id": verified.manifest.backup_id,
            "node_id": verified.manifest.node_id,
            "manifest_digest": verified.manifest.manifest_digest,
            "archive_blake3": verified.archive_blake3,
            "entries_count": verified.manifest.entries.len() + 1,
            "archive_bytes": verified.archive_bytes,
        }),
    )
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct RestoreQuery {
    no_auto_pin: Option<String>,
}

/// `POST /api/backup/restore` (optional `?no_auto_pin=1` for host sovereignty)
pub(super) async fn api_backup_restore_post(
    State(state): State<AppState>,
    Query(query): Query<RestoreQuery>,
    body: Bytes,
) -> Response {
    if body.is_empty() || body.len() > MAX_BACKUP_HTTP_BYTES {
        return error_json(
            StatusCode::BAD_REQUEST,
            "invalid_archive_size",
            "archive payload must be non-empty and within size limit",
        );
    }

    let work = match ScopedTempDir::create("backup-restore") {
        Ok(d) => d,
        Err(err) => {
            return error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "temp_dir_failed",
                err.to_string(),
            );
        }
    };
    let archive_path = work.path().join("restore.idb2");
    if let Err(err) = fs::write(&archive_path, &body) {
        return error_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            "io_error",
            err.to_string(),
        );
    }

    let no_auto_pin = query
        .no_auto_pin
        .as_deref()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let restored_dir = work.path().join("restored");
    let opts = NodeRestoreOptions {
        allow_overwrite: false,
        no_auto_pin,
        restore_mono_ms: unix_now_ms().max(1),
        max_archive_bytes: MAX_BACKUP_HTTP_BYTES as u64,
    };

    // Fail-closed: restore_node_backup verifies EVERY entry & store before returning.
    let summary = match restore_node_backup(&archive_path, &restored_dir, &opts) {
        Ok(s) => s,
        Err(err) => {
            return error_json(
                StatusCode::BAD_REQUEST,
                "backup_restore_failed",
                err.to_string(),
            );
        }
    };

    // Hydrate verified GamePersistenceSnapshot from restored .game-persistence.redb
    // into a fresh in-memory store BEFORE swapping into live state.
    let gp_file = restored_dir.join(DEFAULT_GAME_PERSISTENCE_FILE_NAME);
    let fresh_store = if gp_file.is_file() {
        let restored_gp = match GamePersistenceStore::open(&gp_file) {
            Ok(s) => s,
            Err(err) => return map_store_err(&err),
        };
        let snap = match restored_gp.export_snapshot() {
            Ok(s) => s,
            Err(err) => return map_store_err(&err),
        };
        let mem = match GamePersistenceStore::in_memory() {
            Ok(m) => m,
            Err(err) => return map_store_err(&err),
        };
        if let Err(err) = mem.import_snapshot(&snap) {
            return map_store_err(&err);
        }
        Some(mem)
    } else {
        None
    };

    if let Some(new_store) = fresh_store {
        let mut guard = state
            .default_home
            .routes_state()
            .persistence_backup
            .inner
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        guard.store = Some(new_store);
    }

    if let Some(resp) = persist_namespace(&state).await {
        return resp;
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "backup_id": summary.backup_id,
            "node_id": summary.node_id,
            "manifest_digest": summary.manifest_digest,
            "restored_entries": summary.restored_entries,
            "restored_bytes": summary.restored_bytes,
            "stores_verified": summary.stores_verified,
            "pinned_instances_demoted_to_autosaved": summary.pinned_instances_demoted_to_autosaved,
        }),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_deny_unknown_fields_tests {
    use super::*;

    #[test]
    fn backup_create_req_accepts_known_fields_and_empty_object() {
        let empty: BackupCreateReq = serde_json::from_str("{}").unwrap();
        assert!(empty.backup_id.is_none());

        let named: BackupCreateReq = serde_json::from_str(r#"{"backup_id":"bkp-001"}"#).unwrap();
        assert_eq!(named.backup_id.as_deref(), Some("bkp-001"));
    }

    #[test]
    fn backup_create_req_rejects_unknown_fields() {
        let err =
            serde_json::from_str::<BackupCreateReq>(r#"{"backup_id":"bkp-001","overwrite":true}"#)
                .unwrap_err();
        assert!(
            err.to_string().contains("unknown field"),
            "unexpected error: {err}"
        );
    }
}
