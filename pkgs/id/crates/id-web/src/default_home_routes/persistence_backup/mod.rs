//! Persisted HTTP state and Axum router for unified game/utility instance
//! persistence, epoch-fenced auto-saves, deterministic replays, and streaming
//! `IDBUNDLE/2` online backup/restore (`/api/instances/*`, `/api/backup/*`).

use std::collections::BTreeMap;
use std::sync::{PoisonError, RwLock};

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::{delete, get, post};
use id_store::instance_persistence::{GamePersistenceSnapshot, GamePersistenceStore};
use serde::{Deserialize, Serialize};

use crate::AppState;

mod backup_handlers;
mod handlers;
#[cfg(test)]
mod tests;

/// Maximum accepted raw `IDBUNDLE/2` HTTP upload size on `/api/backup/{verify,restore}` (16 MiB).
pub(crate) const MAX_BACKUP_HTTP_BYTES: usize = 16 * 1024 * 1024;

/// Canonical maximum single auto-save / keyframe payload size shared with `id-core` (16 MiB).
pub(crate) const MAX_AUTOSAVE_PAYLOAD_BYTES: usize =
    id_core::game_persistence::MAX_AUTOSAVE_PAYLOAD_BYTES;

/// Maximum number of backups retained in the online backup catalog.
pub(crate) const MAX_STORED_BACKUPS: usize = 32;

/// Maximum total byte footprint across all archives in the online backup catalog (64 MiB).
pub(crate) const MAX_TOTAL_BACKUP_CATALOG_BYTES: usize = 64 * 1024 * 1024;

/// Metadata + verified archive bytes for one online `IDBUNDLE/2` backup held in
/// the node's backup catalog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredBackupRecord {
    /// Backup identifier from `NodeBackupManifest::backup_id`.
    pub(crate) backup_id: String,
    /// Source node identifier from `NodeBackupManifest::node_id`.
    pub(crate) node_id: String,
    /// Creation timestamp in milliseconds.
    pub(crate) created_at_ms: u64,
    /// Lowercase 64-hex BLAKE3 digest of `NodeBackupManifest`.
    pub(crate) manifest_digest: String,
    /// Lowercase 64-hex BLAKE3 digest of the full `IDBUNDLE/2` archive bytes.
    pub(crate) archive_blake3: String,
    /// Count of payload entries (excluding `manifest.json`).
    pub(crate) entries_count: usize,
    /// Raw verified `IDBUNDLE/2` archive bytes.
    pub(crate) archive_bytes: Vec<u8>,
}

/// Serializable persisted snapshot of both [`GamePersistenceStore`] and the
/// verified online backup catalog (stored ACID in `NS_PERSISTENCE_BACKUP` of
/// `DefaultHomeStore` so all state survives cold restarts cleanly and stays
/// 100% isolated in memory under `--ephemeral`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PersistenceBackupPersisted {
    #[serde(default)]
    pub(crate) store_snapshot: GamePersistenceSnapshot,
    #[serde(default)]
    pub(crate) backups: BTreeMap<String, StoredBackupRecord>,
}

/// Inner synchronized state for `/api/instances/*` and `/api/backup/*`.
#[derive(Debug)]
pub(crate) struct PersistenceBackupInner {
    pub(crate) store: Option<GamePersistenceStore>,
    pub(crate) backups: BTreeMap<String, StoredBackupRecord>,
}

impl Default for PersistenceBackupInner {
    fn default() -> Self {
        let store = match GamePersistenceStore::in_memory() {
            Ok(s) => Some(s),
            Err(err) => {
                tracing::error!(error = %err, "failed to create in-memory GamePersistenceStore");
                None
            }
        };
        Self {
            store,
            backups: BTreeMap::new(),
        }
    }
}

/// Per-[`AppState`] ACID-persisted state for `/api/instances/*` and `/api/backup/*`.
#[derive(Debug, Default)]
pub(crate) struct PersistenceBackupState {
    pub(crate) inner: RwLock<PersistenceBackupInner>,
}

impl PersistenceBackupState {
    /// Snapshot this state namespace to deterministic JSON bytes for ACID
    /// persistence in `DefaultHomeStore`.
    pub(crate) fn snapshot_json_bytes(&self) -> Result<Vec<u8>, serde_json::Error> {
        let guard = self.inner.read().unwrap_or_else(PoisonError::into_inner);
        let store_snapshot = guard
            .store
            .as_ref()
            .and_then(|s| s.export_snapshot().ok())
            .unwrap_or_default();
        let persisted = PersistenceBackupPersisted {
            store_snapshot,
            backups: guard.backups.clone(),
        };
        serde_json::to_vec(&persisted)
    }

    /// Hydrate this state namespace from persisted JSON bytes.
    pub(crate) fn from_persisted_bytes(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let persisted: PersistenceBackupPersisted = serde_json::from_slice(bytes)?;
        let inner = PersistenceBackupInner::default();
        if let Some(store) = &inner.store
            && let Err(err) = store.import_snapshot(&persisted.store_snapshot)
        {
            tracing::warn!(
                error = %err,
                "failed to import persisted GamePersistenceSnapshot; starting with empty store"
            );
        }
        Ok(Self {
            inner: RwLock::new(PersistenceBackupInner {
                store: inner.store,
                backups: persisted.backups,
            }),
        })
    }
}

/// Build the Axum router for `/api/instances/*` and `/api/backup/*`.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/instances",
            get(handlers::api_instances_list).post(handlers::api_instances_create),
        )
        .route("/api/instances/{id}", get(handlers::api_instance_get))
        .route(
            "/api/instances/{id}/policy",
            post(handlers::api_instance_policy_post),
        )
        .route(
            "/api/instances/{id}/autosave",
            post(handlers::api_instance_autosave_post).layer(DefaultBodyLimit::max(
                MAX_AUTOSAVE_PAYLOAD_BYTES + 256 * 1024,
            )),
        )
        .route(
            "/api/instances/{id}/autosave/latest",
            get(handlers::api_instance_autosave_latest),
        )
        .route(
            "/api/instances/{id}/autosaves",
            get(handlers::api_instance_autosaves_list),
        )
        .route(
            "/api/instances/{id}/replay/frame",
            post(handlers::api_instance_replay_frame_post).layer(DefaultBodyLimit::max(
                MAX_AUTOSAVE_PAYLOAD_BYTES + 256 * 1024,
            )),
        )
        .route(
            "/api/instances/{id}/replay",
            get(handlers::api_instance_replay_get),
        )
        .route(
            "/api/instances/{id}/replay/verify",
            get(handlers::api_instance_replay_verify),
        )
        .route(
            "/api/instances/{id}/replay/seek",
            get(handlers::api_instance_replay_seek),
        )
        .route(
            "/api/backup/create",
            post(backup_handlers::api_backup_create_post),
        )
        .route(
            "/api/backup/list",
            get(backup_handlers::api_backup_list_get),
        )
        .route(
            "/api/backup/{backup_id}/download",
            get(backup_handlers::api_backup_download_get),
        )
        .route(
            "/api/backup/{backup_id}",
            delete(backup_handlers::api_backup_delete),
        )
        .route(
            "/api/backup/verify",
            post(backup_handlers::api_backup_verify_post)
                .layer(DefaultBodyLimit::max(MAX_BACKUP_HTTP_BYTES)),
        )
        .route(
            "/api/backup/restore",
            post(backup_handlers::api_backup_restore_post)
                .layer(DefaultBodyLimit::max(MAX_BACKUP_HTTP_BYTES)),
        )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_deny_unknown_fields_tests {
    use super::*;

    #[test]
    fn stored_backup_record_rejects_unknown_field() {
        let valid = r#"{
            "backup_id": "bkp-1",
            "node_id": "node-1",
            "created_at_ms": 1700000000000,
            "manifest_digest": "0000000000000000000000000000000000000000000000000000000000000000",
            "archive_blake3": "1111111111111111111111111111111111111111111111111111111111111111",
            "entries_count": 2,
            "archive_bytes": [1, 2, 3]
        }"#;
        let parsed: StoredBackupRecord = serde_json::from_str(valid).unwrap();
        assert_eq!(parsed.backup_id, "bkp-1");

        let with_extra = r#"{
            "backup_id": "bkp-1",
            "node_id": "node-1",
            "created_at_ms": 1700000000000,
            "manifest_digest": "0000000000000000000000000000000000000000000000000000000000000000",
            "archive_blake3": "1111111111111111111111111111111111111111111111111111111111111111",
            "entries_count": 2,
            "archive_bytes": [1, 2, 3],
            "injected_authority": "admin"
        }"#;
        let err = serde_json::from_str::<StoredBackupRecord>(with_extra).unwrap_err();
        assert!(
            err.to_string().contains("unknown field"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn persistence_backup_persisted_rejects_unknown_top_level_and_nested_fields() {
        let valid = br#"{"backups":{}}"#;
        assert!(PersistenceBackupState::from_persisted_bytes(valid).is_ok());

        let unknown_top = br#"{"backups":{},"extra_flag":true}"#;
        let err_top = PersistenceBackupState::from_persisted_bytes(unknown_top).unwrap_err();
        assert!(
            err_top.to_string().contains("unknown field"),
            "unexpected error: {err_top}"
        );

        let unknown_nested = br#"{
            "backups": {
                "bkp-1": {
                    "backup_id": "bkp-1",
                    "node_id": "node-1",
                    "created_at_ms": 1,
                    "manifest_digest": "aa",
                    "archive_blake3": "bb",
                    "entries_count": 0,
                    "archive_bytes": [],
                    "unexpected": 1
                }
            }
        }"#;
        let err_nested = PersistenceBackupState::from_persisted_bytes(unknown_nested).unwrap_err();
        assert!(
            err_nested.to_string().contains("unknown field"),
            "unexpected error: {err_nested}"
        );
    }
}
