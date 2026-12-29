#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_cli::publications::{
    KNOWN_EXPLORER_ROUTES, Placement, Publication, Registry, canonicalize_mount_path,
    shadowed_explorer_route,
};

#[test]
fn canonicalize_mount_path_and_shadow_detection() {
    assert!(!KNOWN_EXPLORER_ROUTES.is_empty());
    assert_eq!(canonicalize_mount_path("/app").unwrap(), "/app");
    assert!(canonicalize_mount_path("/app/").is_err());
    assert!(canonicalize_mount_path("no-leading-slash").is_err());
    assert!(shadowed_explorer_route("/custom-app", &["/api", "/ws"]).is_none());
    assert_eq!(
        shadowed_explorer_route("/api/v1", &["/api"]),
        Some("/api".to_owned())
    );
}

#[test]
fn registry_publish_unpublish_and_disk_roundtrip() {
    let mut reg = Registry::default();
    let placement = Placement::PathMount {
        path: "/notes".to_owned(),
    };
    assert_eq!(placement.describe(), "path /notes");

    let pub_item = Publication {
        world: "notes-world".to_owned(),
        placement: placement.clone(),
        acknowledge_shadow: false,
    };
    assert!(reg.publish(pub_item.clone(), &["/api"]).unwrap().is_none());
    // Duplicate placement must fail
    assert!(reg.publish(pub_item, &["/api"]).is_err());
    assert!(reg.boot_warnings(&["/api"]).is_empty());

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("publications.json");
    reg.save(&file).unwrap();
    let loaded = Registry::load(&file).unwrap();
    assert_eq!(loaded, reg);

    let removed = reg.unpublish(&placement).unwrap();
    assert_eq!(removed.world, "notes-world");
    assert!(reg.publications.is_empty());
}
