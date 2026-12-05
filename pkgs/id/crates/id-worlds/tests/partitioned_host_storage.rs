//! Persistent jurisdiction metadata for partitioned host worlds.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;

use id_worlds::host::{HostFile, WorldRecord};
use proptest::prelude::*;
use tempfile::tempdir;

/// Oracle: the original f0d860cd0a8 roundtrip regression preserves the label,
/// including an actual atomic save followed by a fresh load.
#[test]
fn host_file_roundtrip_preserves_world_jurisdiction() {
    let root = tempdir().expect("temporary host root");
    let mut encoded =
        serde_json::to_value(HostFile::empty(root.path())).expect("empty host file serializes");
    encoded["worlds"]["arena"] = serde_json::json!({
        "state": "asleep",
        "jurisdiction": "eu"
    });
    fs::write(
        HostFile::path_for(root.path()),
        serde_json::to_vec_pretty(&encoded).expect("partitioned host file encodes"),
    )
    .expect("partitioned host file writes");

    let loaded = HostFile::load(root.path()).expect("partitioned host file loads");
    loaded.save(root.path()).expect("host file saves");
    let reloaded = HostFile::load(root.path()).expect("saved host file loads");
    let saved = serde_json::to_value(&reloaded).expect("loaded host file serializes");
    assert_eq!(saved["worlds"]["arena"]["jurisdiction"], "eu");
    assert_eq!(reloaded.worlds["arena"].jurisdiction(), Some("eu"));
    let mut rebound = reloaded.clone();
    rebound.bind_jurisdiction("arena", "eu").unwrap();
    assert_eq!(rebound, reloaded);
    assert!(rebound.bind_jurisdiction("arena", "us").is_err());
    assert_eq!(rebound, reloaded);
}

/// Oracle: old schema records and directory rebuilds have no authority from
/// which to assign a label, and load/save must not invent one.
#[test]
fn test_legacy_and_rebuilt_worlds_remain_unassigned() {
    let root = tempdir().unwrap();
    let mut encoded = serde_json::to_value(HostFile::empty(root.path())).unwrap();
    encoded["worlds"]["eu"] = serde_json::json!({"state": "asleep"});
    fs::write(HostFile::path_for(root.path()), encoded.to_string()).unwrap();
    let loaded = HostFile::load(root.path()).unwrap();
    assert_eq!(loaded.worlds["eu"].jurisdiction(), None);
    loaded.save(root.path()).unwrap();
    assert_eq!(HostFile::load(root.path()).unwrap(), loaded);
    assert!(
        serde_json::to_value(&loaded).unwrap()["worlds"]["eu"]
            .get("jurisdiction")
            .is_none()
    );

    fs::create_dir(root.path().join("eu")).unwrap();
    fs::write(root.path().join("eu/journal.jsonl"), "").unwrap();
    let rebuilt = HostFile::rebuild(root.path()).unwrap();
    assert_eq!(rebuilt.worlds["eu"].jurisdiction(), None);
}

/// Oracle: malformed labels refuse both explicit assignment and persistent
/// input; an unknown world cannot be created as a binding side effect.
#[test]
fn test_invalid_or_unknown_binding_leaves_catalog_unchanged() {
    let root = tempdir().unwrap();
    let mut file = HostFile::empty(root.path());
    file.worlds.insert("arena".into(), WorldRecord::default());
    let original = file.clone();
    for label in ["", "EU", "eu/us", " eu", "é", &"a".repeat(64)] {
        assert!(file.bind_jurisdiction("arena", label).is_err());
        assert_eq!(file, original);
        let mut encoded = serde_json::to_value(&file).unwrap();
        encoded["worlds"]["arena"]["jurisdiction"] = serde_json::json!(label);
        fs::write(HostFile::path_for(root.path()), encoded.to_string()).unwrap();
        assert!(HostFile::load(root.path()).is_err());
    }
    assert!(file.bind_jurisdiction("missing", "eu").is_err());
    assert_eq!(file, original);
}

proptest! {
    /// Oracle: immutable-binding state model: None -> A; A -> A is identity;
    /// A -> B is refusal with the entire host record unchanged when A != B.
    #[test]
    fn test_binding_follows_immutable_state_model(
        first in "[a-z0-9-]{1,63}",
        second in "[a-z0-9-]{1,63}",
    ) {
        let mut file = HostFile::empty(std::path::Path::new("."));
        file.worlds.insert("arena".into(), WorldRecord::default());
        file.bind_jurisdiction("arena", &first).unwrap();
        prop_assert_eq!(file.worlds["arena"].jurisdiction(), Some(first.as_str()));
        let bound = file.clone();
        file.bind_jurisdiction("arena", &first).unwrap();
        prop_assert_eq!(&file, &bound);
        let result = file.bind_jurisdiction("arena", &second);
        prop_assert_eq!(result.is_ok(), first == second);
        prop_assert_eq!(&file, &bound);
        let back: HostFile = serde_json::from_value(serde_json::to_value(&file).unwrap()).unwrap();
        prop_assert_eq!(back, bound);
    }
}
