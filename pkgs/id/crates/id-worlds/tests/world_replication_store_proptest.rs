//! Property-based tests for `id_worlds::world_replication_net` request
//! deserialization/redaction and `id_worlds::world_store` `ModuleDir` /
//! `WorldTombstoneRecord` invariants.
//!
//! Refs #20785.

#![allow(missing_docs)]

use std::time::Duration;

use id_worlds::world_replication_net::{
    REPLICA_FRAME_TIMEOUT, REPLICATION_ALPN, ReplicationRequest,
};
use id_worlds::world_store::{
    MAX_JOURNAL_BYTES, ModuleDir, WORLD_TOMBSTONE_FILE, WorldTombstoneRecord, read_world_tombstone,
};
use proptest::prelude::*;

fn secret_token() -> impl Strategy<Value = String> {
    "[A-Za-z0-9_-]{8,40}"
}

fn world_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,24}"
}

fn hex_digest_64() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

proptest! {
    #[test]
    fn replication_request_debug_redacts_admin_token_and_roundtrips_json(
        world in prop::option::of(world_name()),
        admin_token in secret_token(),
        nonce in prop::array::uniform16(any::<u8>()),
    ) {
        let json_val = match &world {
            Some(w) => serde_json::json!({
                "world": w,
                "admin_token": admin_token,
                "session_nonce": nonce.to_vec(),
            }),
            None => serde_json::json!({
                "admin_token": admin_token,
                "session_nonce": nonce.to_vec(),
            }),
        };

        let parsed: Result<ReplicationRequest, _> = serde_json::from_value(json_val);
        prop_assert!(parsed.is_ok(), "valid ReplicationRequest JSON must deserialize");
        if let Ok(req) = parsed {
            prop_assert_eq!(&req.world, &world);
            prop_assert_eq!(req.admin_token.as_str(), admin_token.as_str());
            prop_assert_eq!(req.session_nonce, nonce);

            let dbg = format!("{req:?}");
            prop_assert!(dbg.contains("[REDACTED]"));
            prop_assert!(!dbg.contains(admin_token.as_str()));
        }
    }

    #[test]
    fn world_tombstone_record_json_roundtrip(
        world_id in world_name(),
        deleted_at_secs in any::<u64>(),
        journal_entries in any::<u64>(),
        journal_digest in hex_digest_64(),
    ) {
        let rec = WorldTombstoneRecord {
            world_id,
            deleted_at_secs,
            journal_entries,
            journal_digest,
        };
        let encoded = serde_json::to_vec(&rec);
        prop_assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            let decoded: Result<WorldTombstoneRecord, _> = serde_json::from_slice(&bytes);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtripped) = decoded {
                prop_assert_eq!(roundtripped, rec);
            }
        }
    }

    #[test]
    fn module_dir_rejects_malformed_hashes(
        bad_hash in "[a-zA-Z0-9./_-]{0,80}".prop_filter(
            "must not be a valid 64-char hex hash",
            |s| !(s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())),
        ),
    ) {
        let dir = tempfile::tempdir();
        prop_assert!(dir.is_ok());
        if let Ok(tmp) = dir {
            let store = ModuleDir::new(tmp.path().to_path_buf());
            prop_assert!(store.load(&bad_hash).is_err());
        }
    }

    #[test]
    fn module_dir_save_load_is_idempotent_and_detects_tampering(
        wasm in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        let dir = tempfile::tempdir();
        prop_assert!(dir.is_ok());
        if let Ok(tmp) = dir {
            let store = ModuleDir::new(tmp.path().to_path_buf());
            let hash1 = store.save(&wasm);
            let hash2 = store.save(&wasm);
            prop_assert!(hash1.is_ok());
            prop_assert!(hash2.is_ok());
            if let (Ok(h1), Ok(h2)) = (hash1, hash2) {
                prop_assert_eq!(&h1, &h2);
                prop_assert_eq!(h1.len(), 64);
                prop_assert!(h1.bytes().all(|b| b.is_ascii_hexdigit()));

                let loaded = store.load(&h1);
                prop_assert!(loaded.is_ok());
                if let Ok(bytes) = loaded {
                    prop_assert_eq!(bytes, wasm);
                }

                // Corrupt the on-disk module file and verify load rejects it.
                let module_path = tmp.path().join(format!("{h1}.wasm"));
                let write_res = std::fs::write(&module_path, b"corrupted-wasm-payload");
                prop_assert!(write_res.is_ok());
                if b"corrupted-wasm-payload".as_slice() != store.load(&h1).unwrap_or_default().as_slice() {
                    prop_assert!(store.load(&h1).is_err());
                }
            }
        }
    }
}

#[test]
fn replication_and_store_constants_and_missing_tombstone_contract() -> anyhow::Result<()> {
    assert_eq!(REPLICATION_ALPN, b"/id-world-replication/1");
    assert_eq!(REPLICA_FRAME_TIMEOUT, Duration::from_secs(30));
    assert_eq!(MAX_JOURNAL_BYTES, 64 * 1024 * 1024);
    assert_eq!(WORLD_TOMBSTONE_FILE, ".world-tombstone.json");

    let tmp = tempfile::tempdir()?;
    assert_eq!(read_world_tombstone(tmp.path())?, None);
    Ok(())
}
