//! Complementary property-based tests for `id_worlds::world_store`
//! content-addressed `ModuleDir` and durable `WorldTombstoneRecord` fences (Refs #20785).

use id_worlds::world_store::{
    FileJournal, ModuleDir, WORLD_TOMBSTONE_FILE, WorldTombstoneRecord, read_world_tombstone,
    record_world_tombstone,
};
use proptest::prelude::*;
use tempfile::tempdir;

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}"
}

fn arb_hex_digest() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

proptest! {
    /// `ModuleDir::save` and `ModuleDir::load` round-trip arbitrary module
    /// payloads with idempotent 64-character lowercase hex hashes.
    #[test]
    fn module_dir_save_load_roundtrip_and_idempotency(
        wasm in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let modules = ModuleDir::new(dir.path().join("modules"));

        let first_hash = modules
            .save(&wasm)
            .map_err(|err| TestCaseError::fail(format!("first save failed: {err}")))?;
        prop_assert_eq!(first_hash.len(), 64);
        prop_assert!(first_hash.bytes().all(|b| b.is_ascii_hexdigit()));

        let second_hash = modules
            .save(&wasm)
            .map_err(|err| TestCaseError::fail(format!("second save failed: {err}")))?;
        prop_assert_eq!(&first_hash, &second_hash);

        let loaded = modules
            .load(&first_hash)
            .map_err(|err| TestCaseError::fail(format!("load failed: {err}")))?;
        prop_assert_eq!(loaded, wasm);
    }

    /// `ModuleDir::load` rejects malformed hashes and detects single-byte
    /// on-disk tampering of stored module files.
    #[test]
    fn module_dir_rejects_invalid_hashes_and_detects_tampering(
        wasm in prop::collection::vec(any::<u8>(), 1..256),
        flip_pos in any::<usize>(),
        bad_hash in prop_oneof![
            "[0-9a-f]{0,63}",
            "[0-9a-f]{65,80}",
            "[g-z]{64}",
            Just("../escape".to_owned()),
        ],
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let modules_path = dir.path().join("modules");
        let modules = ModuleDir::new(modules_path.clone());

        prop_assert!(modules.load(&bad_hash).is_err());

        let hash = modules
            .save(&wasm)
            .map_err(|err| TestCaseError::fail(format!("save failed: {err}")))?;
        let stored_path = modules_path.join(format!("{hash}.wasm"));
        let mut corrupted = std::fs::read(&stored_path)
            .map_err(|err| TestCaseError::fail(format!("read stored wasm failed: {err}")))?;
        let idx = flip_pos % corrupted.len();
        corrupted[idx] ^= 0x01;
        std::fs::write(&stored_path, &corrupted)
            .map_err(|err| TestCaseError::fail(format!("write corrupted wasm failed: {err}")))?;

        prop_assert!(
            modules.load(&hash).is_err(),
            "tampered module bytes must fail hash verification"
        );
    }

    /// `WorldTombstoneRecord` round-trips via JSON and `read_world_tombstone`
    /// cleanly distinguishes absent, valid, and malformed sidecars.
    #[test]
    fn world_tombstone_record_json_roundtrip_and_sidecar_read(
        world_id in arb_world_id(),
        deleted_at_secs in any::<u64>(),
        journal_entries in any::<u64>(),
        journal_digest in arb_hex_digest(),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;

        // Absent sidecar -> Ok(None)
        let absent = read_world_tombstone(dir.path())
            .map_err(|err| TestCaseError::fail(format!("absent read failed: {err}")))?;
        prop_assert_eq!(absent, None);

        let record = WorldTombstoneRecord {
            world_id,
            deleted_at_secs,
            journal_entries,
            journal_digest,
        };
        let encoded = serde_json::to_vec(&record)
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let sidecar = dir.path().join(WORLD_TOMBSTONE_FILE);
        std::fs::write(&sidecar, &encoded)
            .map_err(|err| TestCaseError::fail(format!("write sidecar failed: {err}")))?;

        let read_back = read_world_tombstone(dir.path())
            .map_err(|err| TestCaseError::fail(format!("valid read failed: {err}")))?;
        prop_assert_eq!(read_back, Some(record));

        // Malformed sidecar -> Err
        std::fs::write(&sidecar, b"{not-valid-json")
            .map_err(|err| TestCaseError::fail(format!("write malformed sidecar failed: {err}")))?;
        prop_assert!(read_world_tombstone(dir.path()).is_err());
    }

    /// `record_world_tombstone` is idempotent against an unchanged journal
    /// head, preserving the original tombstone record on repeat calls.
    #[test]
    fn record_world_tombstone_is_idempotent_on_same_journal_head(
        world_id in arb_world_id(),
        first_ts in 1_000_000u64..=2_000_000_000,
        second_ts in 1_000_000u64..=2_000_000_000,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let journal_path = dir.path().join("journal.jsonl");
        {
            let (_journal, _entries) = FileJournal::open(&journal_path, &world_id)
                .map_err(|err| TestCaseError::fail(format!("journal open failed: {err}")))?;
        }

        let first = record_world_tombstone(dir.path(), &world_id, None, first_ts)
            .map_err(|err| TestCaseError::fail(format!("first tombstone failed: {err}")))?;
        prop_assert_eq!(&first.world_id, &world_id);
        prop_assert_eq!(first.deleted_at_secs, first_ts);
        prop_assert_eq!(first.journal_digest.len(), 64);

        let second = record_world_tombstone(dir.path(), &world_id, None, second_ts)
            .map_err(|err| TestCaseError::fail(format!("repeat tombstone failed: {err}")))?;
        prop_assert_eq!(second, first);
    }

    /// `record_world_tombstone` refuses to overwrite a pre-existing tombstone
    /// whose digest conflicts with the current journal head.
    #[test]
    fn record_world_tombstone_refuses_conflicting_existing_sidecar(
        world_id in arb_world_id(),
        deleted_at_secs in 1_000_000u64..=2_000_000_000,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let journal_path = dir.path().join("journal.jsonl");
        {
            let (_journal, _entries) = FileJournal::open(&journal_path, &world_id)
                .map_err(|err| TestCaseError::fail(format!("journal open failed: {err}")))?;
        }

        let conflicting = WorldTombstoneRecord {
            world_id: world_id.clone(),
            deleted_at_secs,
            journal_entries: 999,
            journal_digest: "0".repeat(64),
        };
        let encoded = serde_json::to_vec(&conflicting)
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        std::fs::write(dir.path().join(WORLD_TOMBSTONE_FILE), &encoded)
            .map_err(|err| TestCaseError::fail(format!("write sidecar failed: {err}")))?;

        prop_assert!(
            record_world_tombstone(dir.path(), &world_id, None, deleted_at_secs).is_err(),
            "conflicting pre-existing tombstone must be refused"
        );
    }
}
