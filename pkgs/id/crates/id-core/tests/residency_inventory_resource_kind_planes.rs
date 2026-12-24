//! Integration oracle verifying that `ResourceKind::ALL` lists all 8
//! deployment resource classes and maps each to its exact `Plane`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::residency::Plane;
use id_core::residency_inventory::ResourceKind;

#[test]
fn all_eight_resource_kinds_map_to_expected_planes() {
    assert_eq!(ResourceKind::ALL.len(), 8);
    assert_eq!(ResourceKind::Journal.plane(), Plane::Storage);
    assert_eq!(ResourceKind::BlobStore.plane(), Plane::Storage);
    assert_eq!(ResourceKind::Replica.plane(), Plane::Storage);
    assert_eq!(ResourceKind::Backup.plane(), Plane::Storage);
    assert_eq!(ResourceKind::Cache.plane(), Plane::Storage);
    assert_eq!(ResourceKind::Outbox.plane(), Plane::Storage);
    assert_eq!(ResourceKind::Telemetry.plane(), Plane::Metadata);
    assert_eq!(ResourceKind::ExecutionHost.plane(), Plane::Processing);
}
