//! Property-based edge-case tests for `id_worlds::host`.
//!
//! Covers `WakeMode` parsing, automated-actor guards, `HostFile` jurisdiction
//! and region binding invariants, save/load and path-traversal guards,
//! storage-pressure `archive_proposals` ordering/pinning rules, and
//! `HostLifecycle` admission/undo/operator-transition invariants.

use std::path::PathBuf;
use std::str::FromStr;

use id_worlds::host::{
    ADMIN_CREATE, Admission, Census, HostFile, HostLifecycle, IDLE_CLOSE, LifecycleState,
    StateChange, WAKE_ON_CONNECT, WakeMode, WorldCensus, WorldRecord, archive_proposals,
    check_operator_actor, is_automated_actor, world_disk_bytes,
};
use proptest::prelude::*;
use tempfile::TempDir;

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,14}"
}

fn jurisdiction_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,12}"
}

fn region_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,16}"
}

fn create_journal_dir(root: &std::path::Path, name: &str) -> std::io::Result<()> {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("journal.jsonl"), b"")?;
    Ok(())
}

proptest! {
    #[test]
    fn wake_mode_display_from_str_and_automated_actor_guards(
        bad_mode in "[a-zA-Z0-9_-]{1,20}",
        op_actor in "[a-z][a-z0-9_-]{2,16}",
    ) {
        for mode in [WakeMode::Connect, WakeMode::Operator] {
            let rendered = mode.to_string();
            let parsed = match WakeMode::from_str(&rendered) {
                Ok(val) => val,
                Err(err) => {
                    prop_assert!(false, "WakeMode::from_str failed for {rendered}: {err:#}");
                    return Ok(());
                }
            };
            prop_assert_eq!(parsed, mode);
        }

        if bad_mode != "connect" && bad_mode != "operator" {
            prop_assert!(WakeMode::from_str(&bad_mode).is_err());
        }

        for auto_actor in [WAKE_ON_CONNECT, IDLE_CLOSE, ADMIN_CREATE] {
            prop_assert!(is_automated_actor(auto_actor));
            prop_assert!(check_operator_actor(auto_actor).is_err());
        }

        if op_actor != WAKE_ON_CONNECT && op_actor != IDLE_CLOSE && op_actor != ADMIN_CREATE {
            prop_assert!(!is_automated_actor(&op_actor));
            prop_assert!(check_operator_actor(&op_actor).is_ok());
        }
    }

    #[test]
    fn host_file_jurisdiction_and_region_binding_invariants(
        j1 in jurisdiction_strategy(),
        j2 in jurisdiction_strategy(),
        region in region_name_strategy(),
    ) {
        prop_assume!(j1 != j2);
        let dir = match TempDir::new() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                return Ok(());
            }
        };
        let root = dir.path();
        for name in ["coord", "shard-same", "shard-other", "shard-alt"] {
            if let Err(err) = create_journal_dir(root, name) {
                prop_assert!(false, "failed to create journal dir: {err}");
                return Ok(());
            }
        }

        let mut file = HostFile::empty(root);
        for name in ["coord", "shard-same", "shard-other", "shard-alt"] {
            prop_assert!(file.adopt(root, name, "operator-alice").is_ok());
        }

        prop_assert!(file.bind_jurisdiction("coord", "").is_err());
        prop_assert!(file.bind_jurisdiction("coord", "UPPER").is_err());
        prop_assert!(file.bind_jurisdiction("coord", &j1).is_ok());
        prop_assert!(file.bind_jurisdiction("coord", &j1).is_ok());
        prop_assert!(file.bind_jurisdiction("coord", &j2).is_err());

        prop_assert!(file.bind_jurisdiction("shard-same", &j1).is_ok());
        prop_assert!(file.bind_jurisdiction("shard-alt", &j1).is_ok());
        prop_assert!(file.bind_jurisdiction("shard-other", &j2).is_ok());

        prop_assert!(file.bind_region("coord", &region, "coord").is_err());
        prop_assert!(file.bind_region("coord", &region, "shard-other").is_err());
        prop_assert!(file.bind_region("coord", &region, "shard-same").is_ok());
        prop_assert!(file.bind_region("coord", &region, "shard-same").is_ok());
        prop_assert!(file.bind_region("coord", &region, "shard-alt").is_err());

        let bound = file
            .worlds
            .get("coord")
            .and_then(|rec| rec.region_shard(&region));
        prop_assert_eq!(bound, Some("shard-same"));
    }

    #[test]
    fn host_file_save_load_and_snapshot_dir_validation(
        world in world_name_strategy(),
        pinned in any::<bool>(),
        operator_wake in any::<bool>(),
        disk_limit in proptest::option::of(1u64..1_000_000u64),
        jurisdiction in jurisdiction_strategy(),
    ) {
        let dir = match TempDir::new() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                return Ok(());
            }
        };
        let root = dir.path();
        if let Err(err) = create_journal_dir(root, &world) {
            prop_assert!(false, "create_journal_dir failed: {err}");
            return Ok(());
        }

        let mut file = HostFile::empty(root);
        prop_assert!(file.adopt(root, &world, "operator-bob").is_ok());
        prop_assert!(file.set_pinned(&world, pinned).is_ok());
        let wake = if operator_wake {
            WakeMode::Operator
        } else {
            WakeMode::Connect
        };
        prop_assert!(file.set_wake(&world, wake).is_ok());
        prop_assert!(file.set_disk_limit(&world, disk_limit).is_ok());
        prop_assert!(file.bind_jurisdiction(&world, &jurisdiction).is_ok());
        prop_assert!(file.set_snapshot_dir(Some(PathBuf::from("relative/snaps"))).is_err());
        prop_assert!(file.set_snapshot_dir(Some(root.join("snaps"))).is_ok());
        prop_assert!(file.save(root).is_ok());

        let loaded = match HostFile::load(root) {
            Ok(val) => val,
            Err(err) => {
                prop_assert!(false, "HostFile::load failed: {err:#}");
                return Ok(());
            }
        };
        let rec = match loaded.worlds.get(&world) {
            Some(r) => r,
            None => {
                prop_assert!(false, "loaded host file missing world");
                return Ok(());
            }
        };
        prop_assert_eq!(rec.pinned, pinned);
        prop_assert_eq!(rec.wake, wake);
        prop_assert_eq!(rec.disk_limit_bytes, disk_limit);
        prop_assert_eq!(rec.jurisdiction(), Some(jurisdiction.as_str()));

        prop_assert!(world_disk_bytes(root, "../escape").is_none());
        prop_assert!(world_disk_bytes(root, "/etc").is_none());
    }

    #[test]
    fn archive_proposals_respect_budget_pinning_and_oldest_first_order(
        b_old in 100u64..1_000u64,
        b_mid in 100u64..1_000u64,
        b_new in 100u64..1_000u64,
        b_pinned in 100u64..1_000u64,
        t_old in 1u64..1_000u64,
        t_step1 in 1u64..1_000u64,
        t_step2 in 1u64..1_000u64,
        budget_ratio in 0u64..100u64,
    ) {
        let t_mid = t_old.saturating_add(t_step1);
        let t_new = t_mid.saturating_add(t_step2);

        let mut file = HostFile::empty(std::path::Path::new("/tmp/proptest-host-empty"));
        // `jurisdiction`/`regions` are private (host.rs), so struct-update
        // syntax is unavailable outside the crate; mutate a default record's
        // public fields instead, leaving the private bindings unassigned.
        let make_rec = |state: LifecycleState, pinned: bool, at_secs: u64| {
            let mut record = WorldRecord::default();
            record.state = state;
            record.pinned = pinned;
            record.history = vec![StateChange {
                at_secs,
                actor: "operator".to_owned(),
                prior: LifecycleState::Asleep,
            }];
            record
        };
        file.worlds.insert("w-old".to_owned(), make_rec(LifecycleState::Asleep, false, t_old));
        file.worlds.insert("w-mid".to_owned(), make_rec(LifecycleState::Asleep, false, t_mid));
        file.worlds.insert("w-new".to_owned(), make_rec(LifecycleState::Asleep, false, t_new));
        file.worlds.insert("w-pin".to_owned(), make_rec(LifecycleState::Asleep, true, t_old));
        file.worlds.insert("w-miss".to_owned(), make_rec(LifecycleState::Asleep, false, t_old));
        file.worlds.insert("w-live".to_owned(), make_rec(LifecycleState::Live, false, t_old));

        let census = Census {
            worlds: vec![
                WorldCensus { name: "w-old".to_owned(), state: LifecycleState::Asleep, journal_bytes: b_old, ..WorldCensus::default() },
                WorldCensus { name: "w-mid".to_owned(), state: LifecycleState::Asleep, journal_bytes: b_mid, ..WorldCensus::default() },
                WorldCensus { name: "w-new".to_owned(), state: LifecycleState::Asleep, journal_bytes: b_new, ..WorldCensus::default() },
                WorldCensus { name: "w-pin".to_owned(), state: LifecycleState::Asleep, journal_bytes: b_pinned, ..WorldCensus::default() },
                WorldCensus { name: "w-miss".to_owned(), state: LifecycleState::Asleep, missing: true, ..WorldCensus::default() },
                WorldCensus { name: "w-live".to_owned(), state: LifecycleState::Live, journal_bytes: 9_999, ..WorldCensus::default() },
            ],
            ..Census::default()
        };

        let total_asleep = b_old
            .saturating_add(b_mid)
            .saturating_add(b_new)
            .saturating_add(b_pinned);

        prop_assert!(archive_proposals(&census, &file, total_asleep).is_empty());

        let budget = total_asleep
            .saturating_mul(budget_ratio)
            .checked_div(100)
            .unwrap_or(0);
        let proposals = archive_proposals(&census, &file, budget);
        for p in &proposals {
            prop_assert_ne!(p.name.as_str(), "w-pin");
            prop_assert_ne!(p.name.as_str(), "w-miss");
            prop_assert_ne!(p.name.as_str(), "w-live");
        }
        for pair in proposals.windows(2) {
            prop_assert!(pair[0].changed_at_secs <= pair[1].changed_at_secs);
        }
    }

    #[test]
    fn host_lifecycle_admit_create_undo_and_operator_transitions(
        world in world_name_strategy(),
        operator in "[a-z][a-z0-9]{3,12}",
    ) {
        prop_assume!(operator != IDLE_CLOSE && operator != WAKE_ON_CONNECT && operator != ADMIN_CREATE);
        let dir = match TempDir::new() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                return Ok(());
            }
        };
        let lifecycle = match HostLifecycle::open(dir.path()) {
            Ok(lc) => lc,
            Err(err) => {
                prop_assert!(false, "HostLifecycle::open failed: {err:#}");
                return Ok(());
            }
        };

        let created = match lifecycle.admit_create(&world) {
            Ok(adm) => adm,
            Err(err) => {
                prop_assert!(false, "admit_create failed: {err:#}");
                return Ok(());
            }
        };
        prop_assert_eq!(created, Admission::Created);
        prop_assert_eq!(lifecycle.state(&world), Some(LifecycleState::Live));

        prop_assert!(lifecycle.undo_wake(&world, Admission::Created).is_ok());
        prop_assert_eq!(lifecycle.state(&world), None);

        prop_assert_eq!(lifecycle.admit_create(&world).ok(), Some(Admission::Created));
        prop_assert!(
            lifecycle
                .operator_transition(&world, LifecycleState::Live, LifecycleState::Asleep, &operator)
                .is_ok()
        );
        prop_assert_eq!(lifecycle.state(&world), Some(LifecycleState::Asleep));

        prop_assert!(
            lifecycle
                .operator_transition(&world, LifecycleState::Asleep, LifecycleState::Archived, &operator)
                .is_ok()
        );
        prop_assert_eq!(lifecycle.state(&world), Some(LifecycleState::Archived));
        prop_assert!(lifecycle.admit_wake(&world).is_err());

        prop_assert!(
            lifecycle
                .operator_transition(&world, LifecycleState::Archived, LifecycleState::Asleep, &operator)
                .is_ok()
        );
        prop_assert_eq!(lifecycle.state(&world), Some(LifecycleState::Asleep));
    }
}
