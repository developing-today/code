//! Property-based tests for `id_worlds::host` (`HostFile`, `LifecycleState`, `WakeMode`).
//!
//! Audited source: `pkgs/id/crates/id-worlds/src/host.rs`.
//! Covers enum Display/FromStr/JSON round-trips, jurisdiction and region-shard
//! binding invariants, snapshot directory validation, and snapshot policy
//! precedence.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::path::PathBuf;
use std::str::FromStr;

use id_worlds::host::{
    HOST_FILE_NAME, HOST_FILE_VERSION, HostFile, HostLifecycle, LifecycleState, WakeMode,
};
use id_worlds::host_snapshots::{MIN_SNAPSHOT_INTERVAL_SECS, SNAPSHOT_DIR_NAME, SnapshotPolicy};
use id_worlds::world_storage::JOURNAL_FILE;
use id_worlds::world_store::FileJournal;
use proptest::prelude::*;

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,14}"
}

fn arb_jurisdiction() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,14}"
}

fn arb_region() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,18}"
}

fn arb_lifecycle_state() -> impl Strategy<Value = LifecycleState> {
    prop_oneof![
        Just(LifecycleState::Live),
        Just(LifecycleState::Asleep),
        Just(LifecycleState::Archived),
    ]
}

fn arb_wake_mode() -> impl Strategy<Value = WakeMode> {
    prop_oneof![Just(WakeMode::Connect), Just(WakeMode::Operator)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn lifecycle_state_and_wake_mode_roundtrip(
        state in arb_lifecycle_state(),
        wake in arb_wake_mode(),
        bad_wake in "[A-Z]{2,10}",
    ) {
        let state_json = serde_json::to_string(&state).unwrap();
        let state_back: LifecycleState = serde_json::from_str(&state_json).unwrap();
        prop_assert_eq!(state, state_back);
        prop_assert_eq!(state_json, format!("\"{state}\""));

        let wake_str = wake.to_string();
        prop_assert_eq!(WakeMode::from_str(&wake_str).unwrap(), wake);
        let wake_json = serde_json::to_string(&wake).unwrap();
        let wake_back: WakeMode = serde_json::from_str(&wake_json).unwrap();
        prop_assert_eq!(wake, wake_back);

        prop_assert!(WakeMode::from_str(&bad_wake).is_err());
    }

    #[test]
    fn host_file_jurisdiction_and_region_binding_invariants(
        coord in arb_world_name(),
        shard_same in arb_world_name(),
        shard_other in arb_world_name(),
        jur_a in arb_jurisdiction(),
        jur_b in arb_jurisdiction(),
        region in arb_region(),
    ) {
        prop_assume!(coord != shard_same && coord != shard_other && shard_same != shard_other);
        prop_assume!(jur_a != jur_b);

        let dir = tempfile::tempdir().unwrap();
        for w in [&coord, &shard_same, &shard_other] {
            let jpath = dir.path().join(w).join(JOURNAL_FILE);
            let (_j, _) = FileJournal::open(&jpath, w).unwrap();
        }
        // Current contract: HostLifecycle::open rebuilds the host file from
        // disk when none exists, registering every journal world it finds —
        // the three worlds above are already in the host file, and an
        // explicit adopt() of any of them now fails as a duplicate.
        let host = HostLifecycle::open(dir.path()).unwrap();
        prop_assert!(host.adopt(&coord, "admin").is_err());

        let mut file = host.snapshot();
        prop_assert!(file.worlds.contains_key(&coord));
        prop_assert!(file.worlds.contains_key(&shard_same));
        prop_assert!(file.worlds.contains_key(&shard_other));
        prop_assert_eq!(file.version, HOST_FILE_VERSION);

        // Jurisdiction binding: idempotent on repeat, refuses reassignment.
        file.bind_jurisdiction(&coord, &jur_a).unwrap();
        file.bind_jurisdiction(&coord, &jur_a).unwrap();
        prop_assert!(file.bind_jurisdiction(&coord, &jur_b).is_err());
        file.bind_jurisdiction(&shard_same, &jur_a).unwrap();
        file.bind_jurisdiction(&shard_other, &jur_b).unwrap();

        // Region binding: refuses empty, self-shard, and cross-jurisdiction shard.
        prop_assert!(file.bind_region(&coord, "", &shard_same).is_err());
        prop_assert!(file.bind_region(&coord, &region, &coord).is_err());
        prop_assert!(file.bind_region(&coord, &region, &shard_other).is_err());

        // Same-jurisdiction shard succeeds and is idempotent.
        file.bind_region(&coord, &region, &shard_same).unwrap();
        file.bind_region(&coord, &region, &shard_same).unwrap();
        prop_assert_eq!(
            file.worlds.get(&coord).and_then(|r| r.region_shard(&region)),
            Some(shard_same.as_str())
        );
        prop_assert_eq!(file.owner_jurisdiction(&coord, &region).unwrap(), jur_a.as_str());
    }

    #[test]
    fn host_file_snapshot_dir_and_policy_precedence(
        world in arb_world_name(),
        host_every in MIN_SNAPSHOT_INTERVAL_SECS..(MIN_SNAPSHOT_INTERVAL_SECS * 10),
        world_every in MIN_SNAPSHOT_INTERVAL_SECS..(MIN_SNAPSHOT_INTERVAL_SECS * 10),
        keep in 1u32..=10u32,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let jpath = dir.path().join(&world).join(JOURNAL_FILE);
        let (_j, _) = FileJournal::open(&jpath, &world).unwrap();
        // As above: open()'s rebuild already registered the journal world.
        let host = HostLifecycle::open(dir.path()).unwrap();
        prop_assert!(host.adopt(&world, "admin").is_err());

        let mut file = host.snapshot();
        prop_assert!(file.worlds.contains_key(&world));
        prop_assert_eq!(HostFile::path_for(dir.path()), dir.path().join(HOST_FILE_NAME));
        prop_assert_eq!(file.snapshot_root(dir.path()), dir.path().join(SNAPSHOT_DIR_NAME));

        // Relative snapshot_dir is rejected.
        prop_assert!(file.set_snapshot_dir(Some(PathBuf::from("relative/snaps"))).is_err());
        let abs_dir = dir.path().join("custom-snaps");
        file.set_snapshot_dir(Some(abs_dir.clone())).unwrap();
        prop_assert_eq!(file.snapshot_root(dir.path()), abs_dir);
        file.set_snapshot_dir(None).unwrap();
        prop_assert_eq!(file.snapshot_root(dir.path()), dir.path().join(SNAPSHOT_DIR_NAME));

        // Policy precedence: off -> host default -> per-world override -> back to host default.
        prop_assert_eq!(file.snapshot_policy(&world), SnapshotPolicy::OFF);
        let host_policy = SnapshotPolicy {
            every_secs: host_every,
            keep,
            max_age_secs: None,
        };
        let world_policy = SnapshotPolicy {
            every_secs: world_every,
            keep,
            max_age_secs: None,
        };
        file.set_snapshot_policy(None, Some(host_policy)).unwrap();
        prop_assert_eq!(file.snapshot_policy(&world), host_policy);
        file.set_snapshot_policy(Some(&world), Some(world_policy)).unwrap();
        prop_assert_eq!(file.snapshot_policy(&world), world_policy);
        file.set_snapshot_policy(Some(&world), None).unwrap();
        prop_assert_eq!(file.snapshot_policy(&world), host_policy);
    }
}
