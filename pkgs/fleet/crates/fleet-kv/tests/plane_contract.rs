#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_kv::blob::{Partition, digest};
use fleet_kv::plane::{
    CAPABILITY_TTL_MS, GRACE_MS, MemoryPlane, PlaneError, STAGING_TTL_MS,
};

#[test]
fn memory_plane_stage_publish_and_reap_lifecycle() {
    assert_eq!(CAPABILITY_TTL_MS, 5 * 60 * 1000);
    assert_eq!(STAGING_TTL_MS, 60 * 60 * 1000);
    assert_eq!(GRACE_MS, 24 * 60 * 60 * 1000);
    assert!(!PlaneError::NotStaged.code().is_empty());

    let mut plane = MemoryPlane::new([7u8; 32]);
    let part = Partition::new("us", "hot");
    let payload = b"staged-blob-data";
    let mut cur = std::io::Cursor::new(payload.as_slice());
    let d = digest(&mut cur).unwrap();

    let mut reader = std::io::Cursor::new(payload.as_slice());
    let receipt = plane.stage(&part, &d, &mut reader, 1_000).unwrap();
    let blob_ref = plane.publish(&receipt, 1_500).unwrap();
    assert!(plane.is_live(&blob_ref));
    assert!(plane.audit().is_empty());

    // Staging another object without publishing gets reaped after STAGING_TTL_MS.
    let payload2 = b"uncommitted-blob";
    let mut cur2 = std::io::Cursor::new(payload2.as_slice());
    let d2 = digest(&mut cur2).unwrap();
    let mut reader2 = std::io::Cursor::new(payload2.as_slice());
    let _ = plane.stage(&part, &d2, &mut reader2, 2_000).unwrap();
    let reaped = plane.reap_staging(2_000 + STAGING_TTL_MS + 1);
    assert_eq!(reaped, 1);
}
