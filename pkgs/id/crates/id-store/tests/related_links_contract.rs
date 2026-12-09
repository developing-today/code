#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::related_links::{
    LINKS_VIEW_KEY, MAX_PATH_REF_BYTES, PathComparison, PathRef, same_target,
};

#[test]
fn path_ref_rejects_traversal_and_compares_normalized_targets() {
    assert!(!LINKS_VIEW_KEY.is_empty());
    assert!(MAX_PATH_REF_BYTES >= 256);

    let p1 = PathRef::new("docs/guide.md").unwrap();
    let p2 = PathRef::new("docs/guide.md").unwrap();
    assert_eq!(p1.as_str(), "docs/guide.md");
    assert_eq!(
        p1.comparison_key(PathComparison::Exact),
        p2.comparison_key(PathComparison::Exact)
    );
    assert!(same_target(&p1, &p2, PathComparison::Nfc));

    for bad in [
        "",
        "/leading/slash",
        "a//b",
        "./dot",
        "../parent",
        "a/../b",
    ] {
        let err = PathRef::new(bad).unwrap_err();
        assert!(!err.class().is_empty());
    }
}
