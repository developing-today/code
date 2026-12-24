//! Integration oracle checking that `Scope::Unscoped` allows world create,
//! open, and restore on an empty residency inventory.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::residency::{Decision, Evidence, EvidenceVerifier, Scope};
use id_core::residency_inventory::{
    Inventory, admit_world_create, admit_world_open, admit_world_restore,
};

struct RejectingVerifier;

impl EvidenceVerifier for RejectingVerifier {
    fn signature_valid(&self, _: &Evidence) -> bool {
        false
    }

    fn revoked(&self, _: &Evidence) -> bool {
        true
    }
}

#[test]
fn unscoped_world_lifecycle_always_allows() {
    let inv = Inventory::new();
    let v = RejectingVerifier;
    assert_eq!(
        admit_world_create(&inv, &Scope::Unscoped, 0, &v),
        Decision::Allow
    );
    assert_eq!(
        admit_world_open(&inv, &Scope::Unscoped, 0, &v),
        Decision::Allow
    );
    assert_eq!(
        admit_world_restore(&inv, &Scope::Unscoped, 0, &v),
        Decision::Allow
    );
}
