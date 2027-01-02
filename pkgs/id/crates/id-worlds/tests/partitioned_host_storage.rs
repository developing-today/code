//! ABI.md drift audit (Run 267, 2027-01-02T08:03:41Z, model: Gemini [generic]):
//! Pure Rust host-side integration test covering partitioned host-world jurisdiction metadata.
//! Verified zero FFI exports or Roc platform ABI symbols (`roc-web-wasm`/`roc-world` ABI.md); no code drift.
//!
//! Persistent jurisdiction metadata for partitioned host worlds.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;

use id_worlds::host::{HostFile, HostLifecycle, WorldRecord};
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

fn catalog_with(root: &std::path::Path, worlds: &[(&str, Option<&str>)]) -> HostFile {
    let mut file = HostFile::empty(root);
    for (name, label) in worlds {
        file.worlds
            .insert((*name).to_owned(), WorldRecord::default());
        if let Some(label) = label {
            file.bind_jurisdiction(name, label).unwrap();
        }
    }
    file
}

fn owner(region: &str) -> (String, id_worlds::world::EntityOwner) {
    (
        "entity-1".to_owned(),
        id_worlds::world::EntityOwner {
            region: region.to_owned(),
            owner_epoch: 4,
        },
    )
}

/// Oracle (#3898): a region binding survives save and reload, and an owner's
/// jurisdiction comes from the bound shard's stored record; a binding that
/// was discarded without saving is gone after reload, so the owner is refused.
#[test]
fn region_bindings_survive_save_and_reload_and_resolve_owner_jurisdiction() {
    let root = tempdir().unwrap();
    let mut file = catalog_with(
        root.path(),
        &[("arena", Some("eu")), ("shard-a", Some("eu"))],
    );
    file.bind_region("arena", "region-a", "shard-a").unwrap();
    file.bind_region("arena", "region-a", "shard-a").unwrap();
    file.save(root.path()).unwrap();

    let reloaded = HostFile::load(root.path()).unwrap();
    assert_eq!(reloaded, file);
    assert_eq!(
        reloaded.worlds["arena"].region_shard("region-a"),
        Some("shard-a")
    );
    assert_eq!(
        reloaded.owner_jurisdiction("arena", "region-a").unwrap(),
        "eu"
    );
    let operations = reloaded
        .recover_handoff_operations_from_catalog("arena", Vec::new(), 8, [owner("region-a")])
        .unwrap();
    assert_eq!(operations.coordinator().world_jurisdiction(), Some("eu"));
    assert_eq!(
        operations
            .coordinator()
            .owner_of("entity-1")
            .unwrap()
            .region,
        "region-a"
    );
    assert!(!operations.handoffs_enabled());

    let mut discarded = reloaded.clone();
    discarded
        .bind_region("arena", "region-b", "shard-a")
        .unwrap();
    drop(discarded);
    let reloaded = HostFile::load(root.path()).unwrap();
    assert_eq!(reloaded.worlds["arena"].region_shard("region-b"), None);
    assert!(
        reloaded
            .recover_handoff_operations_from_catalog("arena", Vec::new(), 8, [owner("region-b")])
            .is_err()
    );
}

/// Oracle (#3898): bind_region refuses every unknown, unassigned, foreign,
/// self or conflicting binding and leaves the catalog exactly as it was.
#[test]
fn region_binding_refusals_leave_the_catalog_unchanged() {
    let root = tempdir().unwrap();
    let mut file = catalog_with(
        root.path(),
        &[
            ("arena", Some("eu")),
            ("shard-a", Some("eu")),
            ("shard-b", Some("eu")),
            ("foreign", Some("us")),
            ("loose", None),
            ("unassigned-world", None),
        ],
    );
    file.bind_region("arena", "region-a", "shard-a").unwrap();
    let before = file.clone();
    for (world, region, shard, why) in [
        ("missing", "region-x", "shard-a", "no world"),
        ("unassigned-world", "region-x", "shard-a", "not assigned"),
        ("arena", "region-x", "missing", "no shard world"),
        ("arena", "region-x", "loose", "not assigned"),
        ("arena", "region-x", "foreign", "another jurisdiction"),
        ("arena", "region-x", "arena", "its own shard"),
        ("arena", "region-a", "shard-b", "already bound"),
        ("arena", "", "shard-a", "region name"),
    ] {
        let error = file.bind_region(world, region, shard).unwrap_err();
        assert!(
            format!("{error:#}").contains(why),
            "{world}/{region}->{shard}: {error:#}"
        );
        assert_eq!(
            file, before,
            "{world}/{region}->{shard} mutated the catalog"
        );
    }
}

/// Oracle (#3898): recovery resolves owners only through the catalog, so an
/// unbound region, a shard removed from the catalog, and a shard whose stored
/// jurisdiction is no longer the world's all fail closed, with no caller
/// label able to stand in.
#[test]
fn catalog_owner_recovery_fails_closed_without_a_valid_shard_binding() {
    let root = tempdir().unwrap();
    let mut file = catalog_with(
        root.path(),
        &[("arena", Some("eu")), ("shard-a", Some("eu"))],
    );
    file.bind_region("arena", "region-a", "shard-a").unwrap();

    let unbound = file
        .recover_handoff_operations_from_catalog("arena", Vec::new(), 8, [owner("region-z")])
        .unwrap_err();
    assert!(format!("{unbound:#}").contains("not bound to a shard"));

    let mut removed = file.clone();
    removed.worlds.remove("shard-a");
    let error = removed
        .recover_handoff_operations_from_catalog("arena", Vec::new(), 8, [owner("region-a")])
        .unwrap_err();
    assert!(format!("{error:#}").contains("no shard world"));

    // A hand-edited host file that moves the shard to another partition.
    file.save(root.path()).unwrap();
    let path = HostFile::path_for(root.path());
    let mut encoded: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    encoded["worlds"]["shard-a"]["jurisdiction"] = serde_json::json!("us");
    fs::write(&path, serde_json::to_vec_pretty(&encoded).unwrap()).unwrap();
    let edited = HostFile::load(root.path()).unwrap();
    let error = edited
        .recover_handoff_operations_from_catalog("arena", Vec::new(), 8, [owner("region-a")])
        .unwrap_err();
    assert!(format!("{error:#}").contains("another jurisdiction"));
}

/// Oracle (#3898): owner registration and handoff destinations on a catalog
/// surface take their jurisdiction from the region map alone. An unbound
/// region is refused and leaves the coordinator exactly as it was; a surface
/// built for another partition is refused; a bound region works, and the
/// destination label recorded in the journal is the shard's stored one.
#[test]
fn catalog_registration_and_handoff_resolve_regions_through_the_catalog() {
    let root = tempdir().unwrap();
    let mut file = catalog_with(
        root.path(),
        &[
            ("arena", Some("eu")),
            ("shard-a", Some("eu")),
            ("shard-b", Some("eu")),
            ("other", Some("us")),
        ],
    );
    file.bind_region("arena", "region-a", "shard-a").unwrap();
    file.bind_region("arena", "region-b", "shard-b").unwrap();

    let mut ops = file.handoff_operations("arena", 7).unwrap();
    let before = ops.coordinator().clone();
    let unbound = file
        .register_owner_from_catalog(&mut ops, "arena", "e1", "region-z", 1)
        .unwrap_err();
    assert!(format!("{unbound:#}").contains("not bound to a shard"));
    assert_eq!(ops.coordinator(), &before);

    let mut foreign_ops = file.handoff_operations("other", 7).unwrap();
    let foreign_before = foreign_ops.coordinator().clone();
    let mismatch = file
        .register_owner_from_catalog(&mut foreign_ops, "arena", "e1", "region-a", 1)
        .unwrap_err();
    assert!(format!("{mismatch:#}").contains("not bound to world"));
    assert_eq!(foreign_ops.coordinator(), &foreign_before);

    file.register_owner_from_catalog(&mut ops, "arena", "e1", "region-a", 1)
        .unwrap();
    assert_eq!(ops.coordinator().owner_of("e1").unwrap().region, "region-a");

    // The surface's feature gate still applies to catalog handoffs.
    let gated = ops.coordinator().clone();
    assert!(
        file.begin_handoff_from_catalog(&mut ops, "arena", "h1", "e1", "region-b", "m", "s", 10)
            .is_err()
    );
    assert_eq!(ops.coordinator(), &gated);

    ops.set_enabled(true);
    let enabled = ops.coordinator().clone();
    let unbound = file
        .begin_handoff_from_catalog(&mut ops, "arena", "h1", "e1", "region-z", "m", "s", 10)
        .unwrap_err();
    assert!(format!("{unbound:#}").contains("not bound to a shard"));
    assert_eq!(ops.coordinator(), &enabled);

    file.begin_handoff_from_catalog(&mut ops, "arena", "h1", "e1", "region-b", "m", "s", 10)
        .unwrap();
    assert!(
        ops.coordinator().journal().iter().any(|entry| matches!(
            entry,
            id_worlds::world::CoordinatorJournalEntry::HandoffStarted {
                destination_jurisdiction: Some(label),
                ..
            } if label == "eu"
        )),
        "the journal should record the shard's stored jurisdiction"
    );
}

/// Oracle (#3898): the lifecycle's bind_jurisdiction and bind_region save,
/// so a fresh lifecycle on the same root resolves the owner through the
/// saved map; a refused binding leaves the file on disk unchanged.
#[test]
fn lifecycle_bindings_are_saved_and_refusals_change_nothing_on_disk() {
    let root = tempdir().expect("temporary host root");
    let file = catalog_with(
        root.path(),
        &[("arena", None), ("shard-a", None), ("shard-us", None)],
    );
    file.save(root.path()).unwrap();

    let lifecycle = HostLifecycle::open(root.path()).unwrap();
    lifecycle.bind_jurisdiction("arena", "eu").unwrap();
    lifecycle.bind_jurisdiction("arena", "eu").unwrap();
    lifecycle.bind_jurisdiction("shard-a", "eu").unwrap();
    lifecycle.bind_jurisdiction("shard-us", "us").unwrap();
    lifecycle
        .bind_region("arena", "region-a", "shard-a")
        .unwrap();
    lifecycle
        .bind_region("arena", "region-a", "shard-a")
        .unwrap();

    let before = fs::read(HostFile::path_for(root.path())).unwrap();
    assert!(lifecycle.bind_jurisdiction("arena", "us").is_err());
    assert!(
        lifecycle
            .bind_region("arena", "region-a", "shard-us")
            .is_err()
    );
    assert!(
        lifecycle
            .bind_region("arena", "region-b", "shard-us")
            .is_err()
    );
    assert!(
        lifecycle
            .bind_region("arena", "region-c", "missing")
            .is_err()
    );
    assert_eq!(fs::read(HostFile::path_for(root.path())).unwrap(), before);

    drop(lifecycle);
    let reopened = HostLifecycle::open(root.path()).unwrap();
    let saved = reopened.snapshot();
    assert_eq!(saved.worlds["arena"].jurisdiction(), Some("eu"));
    assert_eq!(
        saved.worlds["arena"].region_shard("region-a"),
        Some("shard-a")
    );
    assert_eq!(saved.worlds["arena"].region_shard("region-b"), None);
    assert_eq!(saved.owner_jurisdiction("arena", "region-a").unwrap(), "eu");
    let recovered = saved
        .recover_handoff_operations_from_catalog("arena", Vec::new(), 3, [owner("region-a")])
        .unwrap();
    assert_eq!(recovered.coordinator().world_jurisdiction(), Some("eu"));
}
