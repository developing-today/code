//! Property-based integration tests for `id_worlds::world_store` (Refs #20785).

#![allow(missing_docs)]

use id_worlds::world_store::{
    BundleInstallHistory, ForkSpec, MAX_JOURNAL_BYTES, ModuleDir, WORLD_JOURNAL_DOMAIN,
    WORLD_TOMBSTONE_FILE, WorldTombstoneRecord, bundle_install_history, read_world_tombstone,
    world_bundle_install_history,
};
use proptest::prelude::*;
use tempfile::TempDir;

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{1,20}"
}

fn hex64_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

proptest! {
    #[test]
    fn world_store_constants_and_fork_spec_invariants(
        from_world_id in world_id_strategy(),
        to_world_id in world_id_strategy(),
        template in any::<bool>(),
    ) {
        prop_assert_eq!(MAX_JOURNAL_BYTES, 64 * 1024 * 1024);
        prop_assert_eq!(WORLD_TOMBSTONE_FILE, ".world-tombstone.json");
        prop_assert_eq!(WORLD_JOURNAL_DOMAIN, "id/worlds/journal");

        let spec = ForkSpec {
            from_world_id: from_world_id.clone(),
            to_world_id: to_world_id.clone(),
            template,
        };
        let cloned = spec.clone();
        prop_assert_eq!(spec, cloned.clone());
        prop_assert_eq!(cloned.from_world_id, from_world_id);
        prop_assert_eq!(cloned.to_world_id, to_world_id);
        prop_assert_eq!(cloned.template, template);
    }

    #[test]
    fn world_tombstone_serde_and_file_roundtrip(
        world_id in world_id_strategy(),
        deleted_at_secs in any::<u64>(),
        journal_entries in any::<u64>(),
        journal_digest in hex64_strategy(),
        corrupt_tail in "[a-zA-Z0-9_]{1,24}",
    ) {
        let dir = match TempDir::new() {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir: {err}"))),
        };

        // Missing tombstone returns Ok(None).
        let absent = match read_world_tombstone(dir.path()) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("read absent tombstone: {err}"))),
        };
        prop_assert_eq!(absent, None);

        let record = WorldTombstoneRecord {
            world_id,
            deleted_at_secs,
            journal_entries,
            journal_digest,
        };
        let encoded = match serde_json::to_vec(&record) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("encode tombstone: {err}"))),
        };
        let path = dir.path().join(WORLD_TOMBSTONE_FILE);
        if let Err(err) = std::fs::write(&path, &encoded) {
            return Err(TestCaseError::fail(format!("write tombstone: {err}")));
        }

        let loaded = match read_world_tombstone(dir.path()) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("read valid tombstone: {err}"))),
        };
        prop_assert_eq!(loaded, Some(record));

        // Malformed JSON tombstone must fail rather than return Ok(None).
        let malformed = format!("{{not-json-{corrupt_tail}");
        if let Err(err) = std::fs::write(&path, malformed.as_bytes()) {
            return Err(TestCaseError::fail(format!("write corrupt tombstone: {err}")));
        }
        prop_assert!(read_world_tombstone(dir.path()).is_err());
    }

    #[test]
    fn module_dir_save_load_roundtrip_and_idempotency(
        wasm in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        let dir = match TempDir::new() {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir: {err}"))),
        };
        let modules = ModuleDir::new(dir.path().join("modules"));

        let hash1 = match modules.save(&wasm) {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("first save: {err}"))),
        };
        prop_assert_eq!(hash1.len(), 64);
        prop_assert!(hash1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        // Saving identical bytes again is idempotent and returns the same hash.
        let hash2 = match modules.save(&wasm) {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("second save: {err}"))),
        };
        prop_assert_eq!(&hash1, &hash2);

        let loaded = match modules.load(&hash1) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("load saved module: {err}"))),
        };
        prop_assert_eq!(loaded, wasm);
    }

    #[test]
    fn module_dir_rejects_invalid_hashes_and_tampered_files(
        wasm in prop::collection::vec(any::<u8>(), 1..256),
        flip_idx in any::<usize>(),
        bad_hash in "[a-zA-Z0-9._/-]{0,80}",
    ) {
        let dir = match TempDir::new() {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir: {err}"))),
        };
        let mod_path = dir.path().join("modules");
        let modules = ModuleDir::new(mod_path.clone());

        // Any hash that is not 64 ASCII hex digits must be rejected.
        if bad_hash.len() != 64 || !bad_hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            prop_assert!(modules.load(&bad_hash).is_err());
        }

        // Tampering with a stored module file must fail hash verification on load.
        let hash = match modules.save(&wasm) {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("save module: {err}"))),
        };
        let stored_file = mod_path.join(format!("{hash}.wasm"));
        let mut tampered = wasm;
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0xff;
        if let Err(err) = std::fs::write(&stored_file, &tampered) {
            return Err(TestCaseError::fail(format!("tamper file: {err}")));
        }
        prop_assert!(modules.load(&hash).is_err());
    }

    #[test]
    fn bundle_install_history_empty_and_missing_journal(
        subdir in "[a-z]{1,10}",
    ) {
        let empty = bundle_install_history(&[]);
        prop_assert_eq!(
            empty,
            BundleInstallHistory {
                installs: Vec::new(),
                complete: true,
            }
        );

        let dir = match TempDir::new() {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir: {err}"))),
        };
        let missing = dir.path().join(subdir);
        prop_assert!(world_bundle_install_history(&missing).is_err());
    }
}
