//! Property-based invariant tests for `world_replication_net` and `world_store`.
//!
//! Guards `ReplicationRequest` deserialization and `Debug` token redaction,
//! replication protocol constants, and `WorldTombstoneRecord` serde and disk-read
//! behavior.

use std::time::Duration;

use id_worlds::world_replication_net::{
    REPLICA_FRAME_TIMEOUT, REPLICATION_ALPN, ReplicationRequest,
};
use id_worlds::world_store::{
    MAX_JOURNAL_BYTES, WORLD_TOMBSTONE_FILE, WorldTombstoneRecord, read_world_tombstone,
};
use proptest::prelude::*;

fn world_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,24}".prop_map(String::from)
}

fn secret_token() -> impl Strategy<Value = String> {
    "tok_[a-zA-Z0-9]{12,32}".prop_map(String::from)
}

fn hex_digest_64() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}".prop_map(String::from)
}

proptest! {
    #[test]
    fn replication_request_deserialize_and_debug_redacts_admin_token(
        world in prop::option::of(world_ident()),
        admin_token in secret_token(),
        session_nonce in any::<[u8; 16]>(),
    ) {
        let mut payload = serde_json::json!({
            "admin_token": admin_token,
            "session_nonce": session_nonce.to_vec(),
        });
        if let Some(ref w) = world
            && let Some(obj) = payload.as_object_mut()
        {
            obj.insert("world".to_owned(), serde_json::Value::from(w.as_str()));
        }

        let req: ReplicationRequest = serde_json::from_value(payload)
            .map_err(|err| TestCaseError::fail(format!("deserialize ReplicationRequest: {err}")))?;
        prop_assert_eq!(req.world.clone(), world);
        prop_assert_eq!(&req.admin_token, &admin_token);
        prop_assert_eq!(req.session_nonce, session_nonce);

        let dbg = format!("{req:?}");
        prop_assert!(dbg.contains("[REDACTED]"));
        prop_assert!(!dbg.contains(&admin_token));
    }

    #[test]
    fn replication_request_rejects_bad_nonce_length_or_missing_token(
        world in world_ident(),
        short_len in 0usize..16usize,
        long_len in 17usize..24usize,
    ) {
        let missing_token = serde_json::json!({
            "world": world,
            "session_nonce": vec![0u8; 16],
        });
        prop_assert!(serde_json::from_value::<ReplicationRequest>(missing_token).is_err());

        let short_nonce = serde_json::json!({
            "admin_token": "tok_abcdefghijkl",
            "session_nonce": vec![1u8; short_len],
        });
        prop_assert!(serde_json::from_value::<ReplicationRequest>(short_nonce).is_err());

        let long_nonce = serde_json::json!({
            "admin_token": "tok_abcdefghijkl",
            "session_nonce": vec![2u8; long_len],
        });
        prop_assert!(serde_json::from_value::<ReplicationRequest>(long_nonce).is_err());
    }

    #[test]
    fn replication_and_store_constants_are_pinned(_dummy in 0u8..1u8) {
        prop_assert_eq!(REPLICATION_ALPN, b"/id-world-replication/1");
        prop_assert_eq!(REPLICA_FRAME_TIMEOUT, Duration::from_secs(30));
        prop_assert_eq!(MAX_JOURNAL_BYTES, 64 * 1024 * 1024);
        prop_assert_eq!(WORLD_TOMBSTONE_FILE, ".world-tombstone.json");
    }

    #[test]
    fn world_tombstone_record_serde_and_disk_read_roundtrip(
        world_id in world_ident(),
        deleted_at_secs in any::<u64>(),
        journal_entries in any::<u64>(),
        journal_digest in hex_digest_64(),
    ) {
        let record = WorldTombstoneRecord {
            world_id,
            deleted_at_secs,
            journal_entries,
            journal_digest,
        };
        let encoded = serde_json::to_string(&record)
            .map_err(|err| TestCaseError::fail(format!("serialize WorldTombstoneRecord: {err}")))?;
        let decoded: WorldTombstoneRecord = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize WorldTombstoneRecord: {err}")))?;
        prop_assert_eq!(&decoded, &record);

        let temp = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("create tempdir: {err}")))?;
        let absent = read_world_tombstone(temp.path())
            .map_err(|err| TestCaseError::fail(format!("read absent tombstone: {err}")))?;
        prop_assert!(absent.is_none());

        std::fs::write(temp.path().join(WORLD_TOMBSTONE_FILE), encoded.as_bytes())
            .map_err(|err| TestCaseError::fail(format!("write tombstone: {err}")))?;
        let present = read_world_tombstone(temp.path())
            .map_err(|err| TestCaseError::fail(format!("read present tombstone: {err}")))?;
        prop_assert_eq!(present, Some(record));
    }

    #[test]
    fn read_world_tombstone_rejects_malformed_json(
        garbage in "[a-z]{1,24}",
    ) {
        let temp = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("create tempdir: {err}")))?;
        std::fs::write(temp.path().join(WORLD_TOMBSTONE_FILE), garbage.as_bytes())
            .map_err(|err| TestCaseError::fail(format!("write corrupt tombstone: {err}")))?;
        prop_assert!(read_world_tombstone(temp.path()).is_err());
    }
}
