#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_web::{
    PublicationMounts, RESERVED_EXPLORER_ROUTES, canonicalize_mount_path, shadowed_reserved_route,
};

#[test]
fn canonicalize_mount_path_accepts_clean_and_rejects_ambiguous() {
    assert_eq!(canonicalize_mount_path("/").unwrap(), "/");
    assert_eq!(
        canonicalize_mount_path("/apps/chess").unwrap(),
        "/apps/chess"
    );

    for bad in [
        "",
        "apps",
        "/apps/",
        "/apps//chess",
        "/apps/../x",
        "/a?b=1",
        "/a#f",
    ] {
        assert!(
            canonicalize_mount_path(bad).is_err(),
            "expected error for {bad:?}"
        );
    }
}

#[test]
fn shadowed_reserved_route_enforces_segment_boundaries() {
    assert!(RESERVED_EXPLORER_ROUTES.contains(&"/api"));
    assert_eq!(shadowed_reserved_route("/"), Some("/"));
    assert_eq!(shadowed_reserved_route("/api/v1"), Some("/api"));
    assert_eq!(shadowed_reserved_route("/world/room"), Some("/world"));
    assert_eq!(shadowed_reserved_route("/worlds"), None);
    assert_eq!(shadowed_reserved_route("/custom-app"), None);
}

#[test]
fn publication_mounts_longest_prefix_lookup_and_unmount() {
    let mounts = PublicationMounts::new();
    mounts.mount("arena", "/games").unwrap();
    mounts.mount("chess", "/games/chess").unwrap();

    // Idempotent same-world mount succeeds; conflicting world fails.
    mounts.mount("arena", "/games").unwrap();
    assert!(mounts.mount("other", "/games").is_err());

    assert_eq!(
        mounts.lookup("/games/chess/match"),
        Some(("/games/chess".to_owned(), "chess".to_owned()))
    );
    assert_eq!(
        mounts.lookup("/games/other"),
        Some(("/games".to_owned(), "arena".to_owned()))
    );
    assert_eq!(mounts.lookup("/games2"), None);
    assert_eq!(mounts.snapshot().len(), 2);

    mounts.unmount("/games/chess").unwrap();
    assert!(mounts.unmount("/games/chess").is_err());
    assert_eq!(
        mounts.lookup("/games/chess/match"),
        Some(("/games".to_owned(), "arena".to_owned()))
    );
}
