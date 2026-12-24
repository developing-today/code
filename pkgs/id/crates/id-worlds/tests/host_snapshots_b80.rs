#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use id_worlds::host_snapshots::{
    MIN_SNAPSHOT_INTERVAL_SECS, SnapshotPolicy, SnapshotSet, is_due, parse_duration_secs,
    parse_set_name, prune_plan, replaces_previous, set_file_name,
};

#[test]
fn snapshot_names_policy_validation_and_duration_parsing() {
    let fname = set_file_name(1_700_000_000, 42);
    assert_eq!(parse_set_name(&fname), Some((1_700_000_000, 42)));
    assert_eq!(parse_set_name("not-a-snapshot.txt"), None);

    assert!(!SnapshotPolicy::OFF.is_on());
    SnapshotPolicy::OFF.validate().unwrap();

    let policy = SnapshotPolicy {
        every_secs: MIN_SNAPSHOT_INTERVAL_SECS,
        keep: 2,
        max_age_secs: Some(3600),
    };
    assert!(policy.is_on());
    policy.validate().unwrap();

    let too_fast = SnapshotPolicy {
        every_secs: MIN_SNAPSHOT_INTERVAL_SECS - 1,
        keep: 2,
        max_age_secs: None,
    };
    assert!(too_fast.validate().is_err());

    assert_eq!(parse_duration_secs("30m").unwrap(), 1800);
    assert_eq!(parse_duration_secs("2h").unwrap(), 7200);
    assert!(!replaces_previous(10, Some("aaa"), 10, "bbb"));
    assert!(replaces_previous(10, Some("aaa"), 10, "aaa"));
}

#[test]
fn due_check_and_prune_plan_respect_keep_and_max_age() {
    let policy = SnapshotPolicy {
        every_secs: 300,
        keep: 2,
        max_age_secs: Some(1_000),
    };
    let sets = vec![
        SnapshotSet {
            world: "w1".to_owned(),
            path: PathBuf::from("/tmp/1.idexport"),
            at_secs: 100,
            entries: 1,
            bytes: 10,
        },
        SnapshotSet {
            world: "w1".to_owned(),
            path: PathBuf::from("/tmp/2.idexport"),
            at_secs: 1_500,
            entries: 2,
            bytes: 20,
        },
        SnapshotSet {
            world: "w1".to_owned(),
            path: PathBuf::from("/tmp/3.idexport"),
            at_secs: 1_900,
            entries: 3,
            bytes: 30,
        },
    ];
    assert!(is_due(&policy, None, 2_000));
    assert!(!is_due(&policy, Some(&sets[2]), 2_000));
    assert!(is_due(&policy, Some(&sets[2]), 2_250));

    let to_prune = prune_plan(&sets, &policy, 2_000);
    assert_eq!(to_prune.len(), 1);
    assert_eq!(to_prune[0].at_secs, 100);
}
