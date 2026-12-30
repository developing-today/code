//! Property-based edge-case tests for `id_worlds::host_migration` (#20785).

use std::path::{Path, PathBuf};

use id_worlds::host::{LifecycleState, WakeMode};
use id_worlds::host_migration::{
    ApplyOutcome, CommitResult, InboundMigrationMarker, MIGRATION_DIR_NAME,
    MIGRATION_RECEIPT_VERSION, MigrationError, MigrationOptions, MigrationOutcome, MigrationPhase,
    MigrationReceipt, MigrationRecord, RollbackResult, check_bound_target_root,
    default_export_path, fresh_migration_id, inbound_marker_path, migrations_dir, parse_source_key,
    read_inbound_marker, read_journal_head, read_receipt_file, remove_inbound_marker,
    source_record_path, write_inbound_marker, write_receipt_file,
};
use id_worlds::world_export::journal_digest_bytes;
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn lifecycle_state_strategy() -> impl Strategy<Value = LifecycleState> {
    prop_oneof![
        Just(LifecycleState::Live),
        Just(LifecycleState::Asleep),
        Just(LifecycleState::Archived),
    ]
}

fn wake_mode_strategy() -> impl Strategy<Value = WakeMode> {
    prop_oneof![
        Just(WakeMode::OnConnect),
        Just(WakeMode::Operator),
    ]
}

fn migration_phase_strategy() -> impl Strategy<Value = MigrationPhase> {
    prop_oneof![
        Just(MigrationPhase::Prepared),
        Just(MigrationPhase::TargetCommitted),
        Just(MigrationPhase::Committed),
        Just(MigrationPhase::RolledBack),
    ]
}

proptest! {
    #[test]
    fn parse_source_key_hex_boundaries(
        raw in any::<[u8; 32]>(),
        uppercase in any::<bool>(),
        short_len in 0_usize..64,
        bad_char in prop_oneof![Just('g'), Just('z'), Just(' '), Just('-'), Just('!')],
    ) {
        let mut hex = encode_hex(&raw);
        if uppercase {
            hex = hex.to_ascii_uppercase();
        }
        let parsed = parse_source_key(&hex)
            .map_err(|err| TestCaseError::fail(format!("valid 64-hex key rejected: {err}")))?;
        prop_assert_eq!(parsed, raw);

        // Truncated hex strings must fail with InvalidInput.
        let short = &hex[..short_len];
        prop_assert!(matches!(
            parse_source_key(short),
            Err(MigrationError::InvalidInput(_))
        ));

        // 64-char string with a non-hex character must fail with InvalidInput.
        let mut corrupted = hex;
        corrupted.pop();
        corrupted.push(bad_char);
        prop_assert!(matches!(
            parse_source_key(&corrupted),
            Err(MigrationError::InvalidInput(_))
        ));
    }

    #[test]
    fn fresh_migration_id_and_path_helpers(
        world in "[a-z][a-z0-9-]{1,20}",
        mig_id in "[0-9a-f]{32}",
    ) {
        let id_a = fresh_migration_id();
        let id_b = fresh_migration_id();
        prop_assert_eq!(id_a.len(), 32);
        prop_assert_eq!(id_b.len(), 32);
        prop_assert!(id_a.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        prop_assert_ne!(id_a, id_b);

        let root = Path::new("/tmp/id-worlds-mig-root");
        let dir = migrations_dir(root);
        prop_assert_eq!(&dir, &root.join(MIGRATION_DIR_NAME));
        prop_assert_eq!(source_record_path(root, &world), dir.join(format!("{world}.json")));
        prop_assert_eq!(
            inbound_marker_path(root, &world),
            dir.join(format!("{world}.inbound.json"))
        );
        prop_assert_eq!(
            default_export_path(root, &world, &mig_id),
            dir.join(format!("{world}-{mig_id}.idexport"))
        );
    }

    #[test]
    fn receipt_and_inbound_marker_roundtrip_and_matching(
        world in "[a-z][a-z0-9-]{1,16}",
        mig_id in "[0-9a-f]{32}",
        head_entries in any::<u64>(),
        digest_bytes in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        nonce_bytes in any::<[u8; 16]>(),
        header_version in any::<u32>(),
        prior_state in lifecycle_state_strategy(),
        prior_wake in wake_mode_strategy(),
        created_at_secs in any::<u64>(),
        committed in any::<bool>(),
    ) {
        let tmp = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let receipt = MigrationReceipt {
            version: MIGRATION_RECEIPT_VERSION,
            migration_id: mig_id,
            world: world.clone(),
            head_entries,
            journal_digest: encode_hex(&digest_bytes),
            source_key: encode_hex(&key_bytes),
            header_version,
            export_nonce: encode_hex(&nonce_bytes),
            export_path: tmp.path().join("bundle.idexport"),
            source_prior_state: prior_state,
            source_prior_wake: prior_wake,
            created_at_secs,
        };

        let receipt_path = tmp.path().join("receipt.json");
        write_receipt_file(&receipt_path, &receipt)
            .map_err(|err| TestCaseError::fail(format!("write_receipt_file failed: {err}")))?;
        let loaded = read_receipt_file(&receipt_path)
            .map_err(|err| TestCaseError::fail(format!("read_receipt_file failed: {err}")))?;
        prop_assert_eq!(&loaded, &receipt);

        // Unsupported version must fail validation on read.
        let mut bad_ver = receipt.clone();
        bad_ver.version = MIGRATION_RECEIPT_VERSION.wrapping_add(1);
        let bad_ver_path = tmp.path().join("bad_ver.json");
        write_receipt_file(&bad_ver_path, &bad_ver)
            .map_err(|err| TestCaseError::fail(format!("write bad_ver failed: {err}")))?;
        prop_assert!(matches!(
            read_receipt_file(&bad_ver_path),
            Err(MigrationError::InvalidInput(_))
        ));

        // Inbound marker round-trip and field-level mismatch detection.
        let marker = InboundMigrationMarker::from_receipt(&receipt, committed);
        prop_assert!(marker.matches_receipt(&receipt));
        write_inbound_marker(tmp.path(), &marker)
            .map_err(|err| TestCaseError::fail(format!("write_inbound_marker failed: {err}")))?;
        let read_back = read_inbound_marker(tmp.path(), &world)
            .map_err(|err| TestCaseError::fail(format!("read_inbound_marker failed: {err}")))?;
        prop_assert_eq!(read_back, Some(marker.clone()));

        let mut mutated = marker;
        mutated.head_entries = mutated.head_entries.wrapping_add(1);
        prop_assert!(!mutated.matches_receipt(&receipt));

        remove_inbound_marker(tmp.path(), &world);
        let after_rm = read_inbound_marker(tmp.path(), &world)
            .map_err(|err| TestCaseError::fail(format!("read after remove failed: {err}")))?;
        prop_assert_eq!(after_rm, None);
    }

    #[test]
    fn migration_phase_display_and_serde_roundtrip(
        phase in migration_phase_strategy(),
        state in lifecycle_state_strategy(),
        world in "[a-z][a-z0-9-]{1,16}",
        entries in any::<u64>(),
        flag in any::<bool>(),
    ) {
        let expected_str = match phase {
            MigrationPhase::Prepared => "prepared",
            MigrationPhase::TargetCommitted => "target_committed",
            MigrationPhase::Committed => "committed",
            MigrationPhase::RolledBack => "rolled_back",
        };
        prop_assert_eq!(phase.to_string(), expected_str);
        let phase_json = serde_json::to_string(&phase)
            .map_err(|err| TestCaseError::fail(format!("serialize phase failed: {err}")))?;
        prop_assert_eq!(&phase_json, &format!("\"{expected_str}\""));
        let decoded_phase: MigrationPhase = serde_json::from_str(&phase_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize phase failed: {err}")))?;
        prop_assert_eq!(decoded_phase, phase);

        let commit = CommitResult {
            world: world.clone(),
            state,
            journal_digest: "aa".repeat(32),
            head_entries: entries,
            already_committed: flag,
        };
        let commit_json = serde_json::to_string(&commit)
            .map_err(|err| TestCaseError::fail(format!("serialize commit failed: {err}")))?;
        let commit_rt: CommitResult = serde_json::from_str(&commit_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize commit failed: {err}")))?;
        prop_assert_eq!(commit_rt, commit);

        let apply = ApplyOutcome {
            world: world.clone(),
            migration_id: "01".repeat(16),
            state,
            entries,
            journal_digest: "bb".repeat(32),
            already_landed: flag,
        };
        let apply_json = serde_json::to_string(&apply)
            .map_err(|err| TestCaseError::fail(format!("serialize apply failed: {err}")))?;
        let apply_rt: ApplyOutcome = serde_json::from_str(&apply_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize apply failed: {err}")))?;
        prop_assert_eq!(apply_rt, apply);

        let rollback = RollbackResult {
            world,
            state,
            rolled_back: true,
        };
        let rb_json = serde_json::to_string(&rollback)
            .map_err(|err| TestCaseError::fail(format!("serialize rollback failed: {err}")))?;
        let rb_rt: RollbackResult = serde_json::from_str(&rb_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize rollback failed: {err}")))?;
        prop_assert_eq!(rb_rt, rollback);

        let opts = MigrationOptions {
            start_on_target: flag,
            export_path: if flag { Some(PathBuf::from("/tmp/x.idexport")) } else { None },
            actor: "operator".to_owned(),
        };
        let opts_json = serde_json::to_string(&opts)
            .map_err(|err| TestCaseError::fail(format!("serialize opts failed: {err}")))?;
        let opts_rt: MigrationOptions = serde_json::from_str(&opts_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize opts failed: {err}")))?;
        prop_assert_eq!(opts_rt, opts);
    }

    #[test]
    fn bound_target_root_and_journal_head_counting(
        lines in prop::collection::vec("[a-z0-9 ]{0,24}", 0..=12),
        trailing_newline in any::<bool>(),
        phase in migration_phase_strategy(),
    ) {
        let tmp_a = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir a failed: {err}")))?;
        let tmp_b = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir b failed: {err}")))?;

        let mut payload = lines.join("\n");
        if trailing_newline && !payload.is_empty() {
            payload.push('\n');
        }
        let expected_newlines = u64::try_from(
            payload.as_bytes().iter().filter(|&&b| b == b'\n').count(),
        )
        .map_err(|err| TestCaseError::fail(format!("newline count conversion failed: {err}")))?;
        std::fs::write(tmp_a.path().join("journal.jsonl"), payload.as_bytes())
            .map_err(|err| TestCaseError::fail(format!("write journal failed: {err}")))?;
        let (entries, digest) = read_journal_head(tmp_a.path())
            .map_err(|err| TestCaseError::fail(format!("read_journal_head failed: {err}")))?;
        prop_assert_eq!(entries, expected_newlines);
        prop_assert_eq!(digest, journal_digest_bytes(payload.as_bytes()));

        let receipt = MigrationReceipt {
            version: MIGRATION_RECEIPT_VERSION,
            migration_id: "ab".repeat(16),
            world: "alpha".to_owned(),
            head_entries: entries,
            journal_digest: journal_digest_bytes(payload.as_bytes()),
            source_key: "11".repeat(32),
            header_version: 1,
            export_nonce: "22".repeat(16),
            export_path: tmp_a.path().join("alpha.idexport"),
            source_prior_state: LifecycleState::Asleep,
            source_prior_wake: WakeMode::OnConnect,
            created_at_secs: 1,
        };
        let mut record = MigrationRecord {
            receipt: receipt.clone(),
            phase,
            target_root: None,
            actor: "operator".to_owned(),
            updated_at_secs: 1,
            last_error: None,
        };
        // Unbound record accepts any target root.
        prop_assert!(check_bound_target_root(&record, tmp_a.path()).is_ok());
        // Bound record accepts the same root and rejects a distinct root.
        record.target_root = Some(tmp_a.path().to_path_buf());
        prop_assert!(check_bound_target_root(&record, tmp_a.path()).is_ok());
        prop_assert!(matches!(
            check_bound_target_root(&record, tmp_b.path()),
            Err(MigrationError::InvalidInput(_))
        ));

        let outcome = MigrationOutcome {
            receipt,
            phase: MigrationPhase::Committed,
            source_state: LifecycleState::Archived,
            target_state: LifecycleState::Asleep,
            resumed: false,
        };
        let out_json = serde_json::to_string(&outcome)
            .map_err(|err| TestCaseError::fail(format!("serialize outcome failed: {err}")))?;
        let out_rt: MigrationOutcome = serde_json::from_str(&out_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize outcome failed: {err}")))?;
        prop_assert_eq!(out_rt, outcome);
    }
}
