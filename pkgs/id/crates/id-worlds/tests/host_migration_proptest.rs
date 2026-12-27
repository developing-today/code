//! Property-based tests for `id_worlds::host_migration`.

use std::path::PathBuf;

use id_worlds::host::{LifecycleState, WakeMode};
use id_worlds::host_migration::{
    InboundMigrationMarker, MIGRATION_DIR_NAME, MIGRATION_RECEIPT_VERSION, MigrationError,
    MigrationOptions, MigrationPhase, MigrationReceipt, default_export_path, fresh_migration_id,
    inbound_marker_path, migrations_dir, parse_source_key, read_inbound_marker, read_journal_head,
    read_receipt_file, remove_inbound_marker, source_record_path, write_inbound_marker,
    write_receipt_file,
};
use proptest::prelude::*;
use tempfile::TempDir;

fn encode_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn encode_hex_upper(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02X}");
    }
    out
}

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}"
}

fn arb_phase() -> impl Strategy<Value = MigrationPhase> {
    prop_oneof![
        Just(MigrationPhase::Prepared),
        Just(MigrationPhase::TargetCommitted),
        Just(MigrationPhase::Committed),
        Just(MigrationPhase::RolledBack),
    ]
}

fn arb_lifecycle() -> impl Strategy<Value = LifecycleState> {
    prop_oneof![
        Just(LifecycleState::Live),
        Just(LifecycleState::Asleep),
        Just(LifecycleState::Archived),
    ]
}

fn arb_wake_mode() -> impl Strategy<Value = WakeMode> {
    prop_oneof![Just(WakeMode::Connect), Just(WakeMode::Operator)]
}

fn make_receipt(
    migration_id: String,
    world: String,
    head_entries: u64,
    digest_bytes: [u8; 32],
    key_bytes: [u8; 32],
    header_version: u32,
    nonce: String,
    prior_state: LifecycleState,
    prior_wake: WakeMode,
    created_at_secs: u64,
) -> MigrationReceipt {
    MigrationReceipt {
        version: MIGRATION_RECEIPT_VERSION,
        migration_id,
        world,
        head_entries,
        journal_digest: encode_hex_lower(&digest_bytes),
        source_key: encode_hex_lower(&key_bytes),
        header_version,
        export_nonce: nonce,
        export_path: PathBuf::from("/tmp/export.idexport"),
        source_prior_state: prior_state,
        source_prior_wake: prior_wake,
        created_at_secs,
    }
}

proptest! {
    #[test]
    fn parse_source_key_roundtrips_and_rejects_malformed(
        raw in any::<[u8; 32]>(),
        bad in "[^0-9a-fA-F]{1,8}|[0-9a-f]{0,63}|[0-9a-f]{65,96}",
    ) {
        let lower = encode_hex_lower(&raw);
        let upper = encode_hex_upper(&raw);
        let p_lower = parse_source_key(&lower)
            .map_err(|e| TestCaseError::fail(format!("lower parse failed: {e}")))?;
        let p_upper = parse_source_key(&upper)
            .map_err(|e| TestCaseError::fail(format!("upper parse failed: {e}")))?;
        prop_assert_eq!(p_lower, raw);
        prop_assert_eq!(p_upper, raw);
        prop_assert!(matches!(
            parse_source_key(&bad),
            Err(MigrationError::InvalidInput(_))
        ));
    }

    #[test]
    fn migration_phase_display_and_json_agree(phase in arb_phase()) {
        let json = serde_json::to_string(&phase)
            .map_err(|e| TestCaseError::fail(format!("serialize phase failed: {e}")))?;
        let expected_quoted = format!("\"{phase}\"");
        prop_assert_eq!(json.as_str(), expected_quoted.as_str());
        let decoded: MigrationPhase = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("deserialize phase failed: {e}")))?;
        prop_assert_eq!(decoded, phase);
    }

    #[test]
    fn path_helpers_anchor_under_migrations_dir(
        world in arb_world_name(),
        mig_id in arb_world_name(),
    ) {
        let root = PathBuf::from("/var/lib/id-worlds-test");
        let mdir = migrations_dir(&root);
        prop_assert_eq!(mdir.clone(), root.join(MIGRATION_DIR_NAME));

        let rec = source_record_path(&root, &world);
        prop_assert_eq!(rec, mdir.join(format!("{world}.json")));

        let marker = inbound_marker_path(&root, &world);
        prop_assert_eq!(marker, mdir.join(format!("{world}.inbound.json")));

        let exp = default_export_path(&root, &world, &mig_id);
        prop_assert_eq!(exp, mdir.join(format!("{world}-{mig_id}.idexport")));

        let id1 = fresh_migration_id();
        let id2 = fresh_migration_id();
        prop_assert!(!id1.is_empty());
        prop_assert_ne!(id1, id2);
    }

    #[test]
    fn receipt_file_and_inbound_marker_roundtrip_and_mismatch_detection(
        world in arb_world_name(),
        migration_id in arb_world_name(),
        nonce in arb_world_name(),
        head_entries in 1u64..=1_000_000,
        header_version in 1u32..=16,
        created_at_secs in 1u64..=2_000_000_000,
        digest_bytes in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        prior_state in arb_lifecycle(),
        prior_wake in arb_wake_mode(),
        committed in any::<bool>(),
    ) {
        let dir = TempDir::new()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let receipt = make_receipt(
            migration_id,
            world.clone(),
            head_entries,
            digest_bytes,
            key_bytes,
            header_version,
            nonce,
            prior_state,
            prior_wake,
            created_at_secs,
        );

        let receipt_path = dir.path().join("receipt.json");
        write_receipt_file(&receipt_path, &receipt)
            .map_err(|e| TestCaseError::fail(format!("write_receipt_file failed: {e}")))?;
        let read_back = read_receipt_file(&receipt_path)
            .map_err(|e| TestCaseError::fail(format!("read_receipt_file failed: {e}")))?;
        prop_assert_eq!(read_back, receipt.clone());

        // Bad receipt version fails closed on read.
        let mut bad_ver = receipt.clone();
        bad_ver.version = MIGRATION_RECEIPT_VERSION.saturating_add(1);
        let bad_path = dir.path().join("bad_receipt.json");
        write_receipt_file(&bad_path, &bad_ver)
            .map_err(|e| TestCaseError::fail(format!("write bad receipt failed: {e}")))?;
        prop_assert!(matches!(
            read_receipt_file(&bad_path),
            Err(MigrationError::InvalidInput(_))
        ));

        // Inbound marker ownership matching and disk round-trip.
        let marker = InboundMigrationMarker::from_receipt(&receipt, committed);
        prop_assert!(marker.matches_receipt(&receipt));

        let mut mutated = receipt.clone();
        mutated.head_entries = receipt.head_entries.saturating_add(1);
        prop_assert!(!marker.matches_receipt(&mutated));

        write_inbound_marker(dir.path(), &marker)
            .map_err(|e| TestCaseError::fail(format!("write_inbound_marker failed: {e}")))?;
        let loaded = read_inbound_marker(dir.path(), &world)
            .map_err(|e| TestCaseError::fail(format!("read_inbound_marker failed: {e}")))?;
        prop_assert_eq!(loaded, Some(marker));

        remove_inbound_marker(dir.path(), &world);
        let after_remove = read_inbound_marker(dir.path(), &world)
            .map_err(|e| TestCaseError::fail(format!("read after remove failed: {e}")))?;
        prop_assert_eq!(after_remove, None);

        let opts = MigrationOptions::default();
        let opts_json = serde_json::to_string(&opts)
            .map_err(|e| TestCaseError::fail(format!("serialize options failed: {e}")))?;
        let opts_back: MigrationOptions = serde_json::from_str(&opts_json)
            .map_err(|e| TestCaseError::fail(format!("deserialize options failed: {e}")))?;
        prop_assert_eq!(opts_back, opts);
    }

    #[test]
    fn read_journal_head_counts_newlines_and_matches_blake3(
        lines in prop::collection::vec("[a-z0-9_{}:\", ]{0,40}", 0..32)
    ) {
        let dir = TempDir::new()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let mut payload = String::new();
        for line in &lines {
            payload.push_str(line);
            payload.push('\n');
        }
        let journal_path = dir.path().join("journal.jsonl");
        std::fs::write(&journal_path, payload.as_bytes())
            .map_err(|e| TestCaseError::fail(format!("write journal failed: {e}")))?;

        let (entries, digest) = read_journal_head(dir.path())
            .map_err(|e| TestCaseError::fail(format!("read_journal_head failed: {e}")))?;
        let expected_entries = u64::try_from(lines.len())
            .map_err(|e| TestCaseError::fail(format!("len conversion failed: {e}")))?;
        let expected_digest = blake3::hash(payload.as_bytes()).to_hex().to_string();

        prop_assert_eq!(entries, expected_entries);
        prop_assert_eq!(digest, expected_digest);
    }
}
