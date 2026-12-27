//! Additive property-based tests for `id_worlds::host_migration` and
//! `id_worlds::host_snapshots` (Run `20261224-212716`).

use std::path::PathBuf;

use id_worlds::host::{LifecycleState, WakeMode};
use id_worlds::host_migration::{
    InboundMigrationMarker, MIGRATION_DIR_NAME, MIGRATION_RECEIPT_VERSION, MigrationPhase,
    MigrationReceipt, default_export_path, fresh_migration_id, inbound_marker_path,
    migrations_dir, parse_source_key, source_record_path,
};
use id_worlds::host_snapshots::{
    MIN_SNAPSHOT_INTERVAL_SECS, SnapshotPolicy, SnapshotSet, SnapshotUsage, is_due,
    parse_duration_secs, parse_set_name, prune_plan, replaces_previous, set_file_name,
};
use proptest::prelude::*;

fn to_lower_hex(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

proptest! {
    #[test]
    fn migration_source_key_paths_and_receipt_roundtrip(
        key_bytes in any::<[u8; 32]>(),
        bad_len in 0usize..63usize,
        world in "[a-z][a-z0-9_-]{1,16}",
        head_entries in 1u64..100_000u64,
        created_at_secs in 1u64..10_000_000u64,
    ) {
        let hex = to_lower_hex(&key_bytes);
        prop_assert_eq!(parse_source_key(&hex).ok(), Some(key_bytes));
        prop_assert!(parse_source_key(&hex[..bad_len]).is_err());

        let id = fresh_migration_id();
        prop_assert_eq!(id.len(), 32);

        let root = PathBuf::from("/tmp/id-worlds-mig");
        let mig_dir = migrations_dir(&root);
        prop_assert_eq!(
            mig_dir.file_name().and_then(|n| n.to_str()),
            Some(MIGRATION_DIR_NAME)
        );
        prop_assert!(source_record_path(&root, &world).starts_with(migrations_dir(&root)));
        prop_assert!(inbound_marker_path(&root, &world).starts_with(migrations_dir(&root)));
        prop_assert!(default_export_path(&root, &world, &id).starts_with(migrations_dir(&root)));

        for phase in [
            MigrationPhase::Prepared,
            MigrationPhase::TargetCommitted,
            MigrationPhase::Committed,
            MigrationPhase::RolledBack,
        ] {
            let Ok(pj) = serde_json::to_string(&phase) else {
                return Err(TestCaseError::fail("MigrationPhase serialize failed"));
            };
            let Ok(pd) = serde_json::from_str::<MigrationPhase>(&pj) else {
                return Err(TestCaseError::fail("MigrationPhase deserialize failed"));
            };
            prop_assert_eq!(pd, phase);
            prop_assert!(!phase.to_string().is_empty());
        }

        let receipt = MigrationReceipt {
            version: MIGRATION_RECEIPT_VERSION,
            migration_id: id.clone(),
            world: world.clone(),
            head_entries,
            journal_digest: hex.clone(),
            source_key: hex,
            header_version: 1,
            export_nonce: id,
            export_path: default_export_path(&root, &world, "abc"),
            source_prior_state: LifecycleState::Asleep,
            source_prior_wake: WakeMode::Connect,
            created_at_secs,
        };
        let marker = InboundMigrationMarker::from_receipt(&receipt, true);
        prop_assert!(marker.matches_receipt(&receipt));

        let Ok(rj) = serde_json::to_string(&receipt) else {
            return Err(TestCaseError::fail("MigrationReceipt serialize failed"));
        };
        let Ok(rd) = serde_json::from_str::<MigrationReceipt>(&rj) else {
            return Err(TestCaseError::fail("MigrationReceipt deserialize failed"));
        };
        prop_assert_eq!(rd, receipt);
    }

    #[test]
    fn snapshot_set_file_name_roundtrips_and_sorts_chronologically(
        t1 in any::<u64>(),
        t2 in any::<u64>(),
        e1 in any::<u64>(),
        e2 in any::<u64>(),
    ) {
        let name1 = set_file_name(t1, e1);
        let name2 = set_file_name(t2, e2);
        prop_assert_eq!(parse_set_name(&name1), Some((t1, e1)));
        prop_assert_eq!(parse_set_name(&name2), Some((t2, e2)));
        prop_assert_eq!(parse_set_name("not-a-snapshot.txt"), None);
        prop_assert_eq!(name1.cmp(&name2), (t1, e1).cmp(&(t2, e2)));
    }

    #[test]
    fn snapshot_policy_validation_due_and_prune_never_drops_newest(
        every_secs in MIN_SNAPSHOT_INTERVAL_SECS..10_000u64,
        keep in 1u32..5u32,
        max_age in 60u64..10_000u64,
        set_count in 1usize..12usize,
    ) {
        prop_assert!(SnapshotPolicy::OFF.validate().is_ok());
        prop_assert!(!SnapshotPolicy::OFF.is_on());

        let bad_interval = SnapshotPolicy {
            every_secs: MIN_SNAPSHOT_INTERVAL_SECS.saturating_sub(1).max(1),
            keep: 1,
            max_age_secs: None,
        };
        prop_assert!(bad_interval.validate().is_err());

        let bad_keep = SnapshotPolicy {
            every_secs,
            keep: 0,
            max_age_secs: None,
        };
        prop_assert!(bad_keep.validate().is_err());

        let policy = SnapshotPolicy {
            every_secs,
            keep,
            max_age_secs: Some(max_age),
        };
        prop_assert!(policy.validate().is_ok());
        prop_assert!(is_due(&policy, None, 1_000));
        prop_assert!(!is_due(&SnapshotPolicy::OFF, None, 1_000));

        let sets: Vec<SnapshotSet> = (0..set_count)
            .map(|i| {
                let at_secs = 1_000u64.saturating_add((i as u64).saturating_mul(500));
                SnapshotSet {
                    world: "world-a".to_owned(),
                    path: PathBuf::from(format!("/tmp/snap-{i}.idexport")),
                    at_secs,
                    entries: (i as u64) + 1,
                    bytes: 128,
                }
            })
            .collect();

        let newest = sets.last();
        let now_secs = 1_000_000u64;
        let plan = prune_plan(&sets, &policy, now_secs);
        if let Some(last) = newest {
            prop_assert!(!plan.contains(last));
        }
        prop_assert!(prune_plan(&sets, &SnapshotPolicy::OFF, now_secs).is_empty());
    }

    #[test]
    fn duration_parsing_replaces_previous_and_usage_saturating_add(
        val in 0u64..100_000u64,
        s1 in any::<u64>(),
        b1 in any::<u64>(),
        s2 in any::<u64>(),
        b2 in any::<u64>(),
        entries in any::<u64>(),
    ) {
        prop_assert_eq!(parse_duration_secs(&format!("{val}")).ok(), Some(val));
        prop_assert_eq!(parse_duration_secs(&format!("{val}s")).ok(), Some(val));
        prop_assert_eq!(parse_duration_secs(&format!("{val}m")).ok(), Some(val * 60));
        prop_assert_eq!(parse_duration_secs(&format!("{val}h")).ok(), Some(val * 3_600));
        prop_assert_eq!(parse_duration_secs(&format!("{val}d")).ok(), Some(val * 86_400));
        prop_assert!(parse_duration_secs("10w").is_err());

        prop_assert!(replaces_previous(entries, Some("abc"), entries, "abc"));
        prop_assert!(!replaces_previous(entries, Some("abc"), entries, "def"));
        prop_assert!(!replaces_previous(entries, Some("abc"), entries.wrapping_add(1), "abc"));

        let u1 = SnapshotUsage { sets: s1, bytes: b1 };
        let u2 = SnapshotUsage { sets: s2, bytes: b2 };
        let sum = u1.saturating_add(u2);
        prop_assert_eq!(sum.sets, s1.saturating_add(s2));
        prop_assert_eq!(sum.bytes, b1.saturating_add(b2));
        prop_assert_eq!(u1.is_empty(), s1 == 0);
    }
}
