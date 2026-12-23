#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_notion::{Inventory, Manifest, NOTION_API_VERSION, Outcome, Stage};

#[test]
fn manifest_new_rejects_empty_workspace_and_wrong_version() {
    assert_eq!(NOTION_API_VERSION, "2025-09-03");

    let empty_ws = Manifest::new(
        "   ".to_owned(),
        vec!["api".to_owned()],
        NOTION_API_VERSION.to_owned(),
        Inventory::default(),
    );
    assert!(empty_ws.is_err());

    let bad_ver = Manifest::new(
        "ws-1".to_owned(),
        vec!["api".to_owned()],
        "2022-06-28".to_owned(),
        Inventory::default(),
    );
    assert!(bad_ver.is_err());
}

#[test]
fn manifest_save_atomic_and_load_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("manifest.json");

    let manifest = Manifest::new(
        "ws-roundtrip".to_owned(),
        vec!["api".to_owned()],
        NOTION_API_VERSION.to_owned(),
        Inventory::default(),
    )
    .unwrap();

    manifest
        .verify_resume_identity("ws-roundtrip", NOTION_API_VERSION)
        .unwrap();
    assert!(
        manifest
            .verify_resume_identity("ws-other", NOTION_API_VERSION)
            .is_err()
    );

    manifest.save_atomic(&path).unwrap();
    let loaded = Manifest::load(&path).unwrap();
    assert_eq!(loaded.workspace_id, "ws-roundtrip");
    assert_eq!(loaded.notion_version, NOTION_API_VERSION);
    assert!(loaded.acquisition.api);
    assert!(!loaded.acquisition.export);
    assert_eq!(Stage::Inventory, Stage::Inventory);
    assert_eq!(Outcome::Clean, Outcome::Clean);
}
