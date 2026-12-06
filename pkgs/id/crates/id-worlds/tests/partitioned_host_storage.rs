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

/// Oracle: catalog and durable journal must agree exactly (including None).
/// Refusal leaves world files unchanged; lifecycle recovery metadata may change.
#[tokio::test]
async fn test_catalog_journal_binding_matrix_on_open_start_and_restart() {
    use id_worlds::host::{LifecycleState, Supervisor, open_in_root};

    for catalog in [None, Some("eu"), Some("us")] {
        for journal in [None, Some("eu"), Some("us")] {
            for mode in ["open", "start", "restart"] {
                let root = tempdir().unwrap();
                let dir = root.path().join("arena");
                fs::create_dir(&dir).unwrap();
                fs::write(dir.join("journal.jsonl"), "").unwrap();
                if let Some(label) = journal {
                    fs::write(
                        dir.join("journal.jsonl.partition.json"),
                        serde_json::json!({"version": 1, "world_id": "arena", "jurisdiction": label}).to_string(),
                    ).unwrap();
                }
                let mut file = HostFile::empty(root.path());
                let mut record = WorldRecord::default();
                if mode == "restart" {
                    record.state = LifecycleState::Live;
                }
                file.worlds.insert("arena".into(), record);
                if let Some(label) = catalog {
                    file.bind_jurisdiction("arena", label).unwrap();
                }
                file.save(root.path()).unwrap();
                let result = match mode {
                    "open" => match open_in_root(root.path(), "arena").await {
                        Ok((service, _)) => service.world().shutdown().await.map(|_| ()),
                        Err(error) => Err(error),
                    },
                    "start" => {
                        let mut supervisor = Supervisor::open(root.path()).await.unwrap();
                        let result = supervisor.start("arena", "test").await.map(|_| ());
                        supervisor.shutdown().await.unwrap();
                        result
                    }
                    _ => match Supervisor::open(root.path()).await {
                        Ok(supervisor) => supervisor.shutdown().await,
                        Err(error) => Err(error),
                    },
                };
                assert_eq!(
                    result.is_ok(),
                    catalog == journal,
                    "{mode}: catalog={catalog:?}, journal={journal:?}: {result:?}"
                );
                assert_eq!(
                    HostFile::load(root.path()).unwrap().worlds["arena"].jurisdiction(),
                    catalog
                );
                if catalog != journal {
                    assert_eq!(fs::read(dir.join("journal.jsonl")).unwrap(), b"");
                    for ancillary in ["directory.jsonl", "petnames.jsonl", "outbox.jsonl"] {
                        assert!(!dir.join(ancillary).exists());
                    }
                }
                if let Some(label) = journal {
                    let sidecar: serde_json::Value = serde_json::from_slice(
                        &fs::read(dir.join("journal.jsonl.partition.json")).unwrap(),
                    )
                    .unwrap();
                    assert_eq!(sidecar["jurisdiction"], label);
                } else {
                    assert!(!dir.join("journal.jsonl.partition.json").exists());
                }
            }
        }
    }
}

/// Oracle: only a valid catalog can supply a partition; its absence grants no
/// authority, and corrupt catalog bytes cannot silently select legacy replay.
#[tokio::test]
async fn test_missing_or_corrupt_catalog_never_supplies_partition_authority() {
    use id_worlds::host::open_in_root;

    for partitioned in [false, true] {
        for corrupt_catalog in [false, true] {
            let root = tempdir().unwrap();
            let dir = root.path().join("arena");
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("journal.jsonl"), "").unwrap();
            if partitioned {
                fs::write(
                    dir.join("journal.jsonl.partition.json"),
                    br#"{"version":1,"world_id":"arena","jurisdiction":"eu"}"#,
                )
                .unwrap();
            }
            if corrupt_catalog {
                fs::write(HostFile::path_for(root.path()), "{").unwrap();
            }
            let opened = open_in_root(root.path(), "arena").await;
            let allowed = !partitioned && !corrupt_catalog;
            assert_eq!(opened.is_ok(), allowed);
            if let Ok((service, _)) = opened {
                service.world().shutdown().await.unwrap();
            }
            if !allowed {
                assert_eq!(fs::read(dir.join("journal.jsonl")).unwrap(), b"");
                for ancillary in ["directory.jsonl", "petnames.jsonl", "outbox.jsonl"] {
                    assert!(!dir.join(ancillary).exists());
                }
            }
            if corrupt_catalog {
                assert_eq!(fs::read(HostFile::path_for(root.path())).unwrap(), b"{");
            } else {
                assert!(!HostFile::path_for(root.path()).exists());
            }
        }
    }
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
