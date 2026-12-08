//! Integration oracle verifying that `Scope::Unscoped` admits world create,
//! open, and restore without consulting deployment inventory records.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::residency::{Decision, Evidence, EvidenceVerifier, Scope};
use id_core::residency_inventory::{
    Inventory, admit_world_create, admit_world_open, admit_world_restore,
};

struct DenyAllVerifier;

impl EvidenceVerifier for DenyAllVerifier {
    fn signature_valid(&self, _: &Evidence) -> bool {
        false
    }

    fn revoked(&self, _: &Evidence) -> bool {
        true
    }
}

#[test]
fn unscoped_world_lifecycle_gates_always_allow() {
    let inv = Inventory::new();
    assert_eq!(
        admit_world_create(&inv, &Scope::Unscoped, 0, &DenyAllVerifier),
        Decision::Allow
    );
    assert_eq!(
        admit_world_open(&inv, &Scope::Unscoped, 0, &DenyAllVerifier),
        Decision::Allow
    );
    assert_eq!(
        admit_world_restore(&inv, &Scope::Unscoped, 0, &DenyAllVerifier),
        Decision::Allow
    );
}
