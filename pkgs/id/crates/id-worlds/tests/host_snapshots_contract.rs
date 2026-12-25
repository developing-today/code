#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use id_worlds::host_snapshots::{
    MIN_SNAPSHOT_INTERVAL_SECS, SnapshotPolicy, SnapshotSet, is_due, parse_duration_secs,
    parse_set_name, prune_plan, replaces_previous, set_file_name,
};

#[test]
fn snapshot_policy_naming_due_and_pruning_rules() {
    assert!(!SnapshotPolicy::OFF.is_on());
    SnapshotPolicy::OFF.validate().unwrap();

    let policy = SnapshotPolicy {
        every_secs: MIN_SNAPSHOT_INTERVAL_SECS,
        keep: 2,
        max_age_secs: Some(3600),
    };
    assert!(policy.is_on());
    policy.validate().unwrap();

    let fname = set_file_name(1_700_000_000, 42);
    assert_eq!(parse_set_name(&fname), Some((1_700_000_000, 42)));
    assert_eq!(parse_set_name("not-a-snapshot.txt"), None);

    let sets = vec![
        SnapshotSet {
            world: "w".to_owned(),
            path: PathBuf::from("a.idexport"),
            at_secs: 1000,
            entries: 1,
            bytes: 10,
        },
        SnapshotSet {
            world: "w".to_owned(),
            path: PathBuf::from("b.idexport"),
            at_secs: 2000,
            entries: 2,
            bytes: 20,
        },
        SnapshotSet {
            world: "w".to_owned(),
            path: PathBuf::from("c.idexport"),
            at_secs: 3000,
            entries: 3,
            bytes: 30,
        },
    ];
    assert!(is_due(
        &policy,
        sets.last(),
        3000 + MIN_SNAPSHOT_INTERVAL_SECS
    ));
    assert!(!is_due(
        &policy,
        sets.last(),
        3000 + MIN_SNAPSHOT_INTERVAL_SECS - 1
    ));

    let to_prune = prune_plan(&sets, &policy, 3100);
    assert_eq!(to_prune.len(), 1);
    assert_eq!(to_prune[0].at_secs, 1000);

    assert!(replaces_previous(5, Some("abc"), 5, "abc"));
    assert!(!replaces_previous(5, Some("abc"), 6, "def"));
    assert_eq!(parse_duration_secs("1h").unwrap(), 3600);
}
