#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::vfs_manifest::{
    EpochKey, Layout, MANIFEST_FORMAT, MANIFEST_SUITE, RECORDS_DIR, SNAPSHOTS_DIR, path_segment,
};

#[test]
fn vfs_manifest_epoch_key_round_trip_and_layout_keys() {
    assert!(!MANIFEST_FORMAT.is_empty());
    assert_eq!(MANIFEST_SUITE, "ed25519");
    assert!(!SNAPSHOTS_DIR.is_empty());
    assert!(!RECORDS_DIR.is_empty());

    let e1 = EpochKey::snapshot(1);
    let e1_t1 = EpochKey::tombstone(1, 1);
    let e2 = EpochKey::snapshot(2);
    assert!(e1 < e1_t1);
    assert!(e1_t1 < e2);

    assert_eq!(EpochKey::parse(&e1.to_text()).unwrap(), e1);
    assert_eq!(EpochKey::parse(&e1_t1.to_text()).unwrap(), e1_t1);
    assert!(EpochKey::parse("not-an-epoch").is_err());

    assert!(!path_segment("ns/with spaces").contains('/'));

    let layout = Layout::new("default", "tenant-1");
    let prefix = layout.manifests_prefix();
    let mkey = layout.manifest_key(e1);
    assert!(mkey.starts_with(&prefix));
    assert!(
        layout
            .snapshot_object_key(e1)
            .starts_with(&layout.manifests_prefix())
    );
}
