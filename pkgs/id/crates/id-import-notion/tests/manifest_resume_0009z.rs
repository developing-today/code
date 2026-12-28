#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_notion::{Inventory, Manifest, NOTION_API_VERSION, Outcome, Stage};

#[test]
fn manifest_validates_workspace_version_and_resume_identity() {
    assert_eq!(NOTION_API_VERSION, "2025-09-03");

    assert!(
        Manifest::new(
            String::new(),
            vec!["api".to_owned()],
            NOTION_API_VERSION.to_owned(),
            Inventory::default(),
        )
        .is_err()
    );

    assert!(
        Manifest::new(
            "ws-0009z".to_owned(),
            vec!["api".to_owned()],
            "2024-01-01".to_owned(),
            Inventory::default(),
        )
        .is_err()
    );

    let manifest = Manifest::new(
        "ws-0009z".to_owned(),
        vec!["api".to_owned(), "export".to_owned()],
        NOTION_API_VERSION.to_owned(),
        Inventory::default(),
    )
    .unwrap();

    assert!(manifest.acquisition.api);
    assert!(manifest.acquisition.export);
    manifest
        .verify_resume_identity("ws-0009z", NOTION_API_VERSION)
        .unwrap();
    assert!(
        manifest
            .verify_resume_identity("ws-mismatch", NOTION_API_VERSION)
            .is_err()
    );
    assert!(
        manifest
            .verify_resume_identity("ws-0009z", "2022-06-28")
            .is_err()
    );
}

#[test]
fn manifest_atomic_save_and_reload_preserves_identity_and_acquisition_flags() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notion-manifest-0009z.json");

    let manifest = Manifest::new(
        "ws-durable-0009z".to_owned(),
        vec!["export".to_owned()],
        NOTION_API_VERSION.to_owned(),
        Inventory::default(),
    )
    .unwrap();

    manifest.save_atomic(&path).unwrap();
    let loaded = Manifest::load(&path).unwrap();
    assert_eq!(loaded.workspace_id, "ws-durable-0009z");
    assert_eq!(loaded.notion_version, NOTION_API_VERSION);
    assert!(!loaded.acquisition.api);
    assert!(loaded.acquisition.export);
    assert_ne!(Stage::Inventory, Stage::Report);
    assert_eq!(Outcome::Clean, Outcome::Clean);
}
