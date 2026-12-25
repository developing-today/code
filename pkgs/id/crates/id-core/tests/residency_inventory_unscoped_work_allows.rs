//! Integration oracle verifying that `Scope::Unscoped` admits
//! `admit_work_submission` even when the inventory is empty.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::residency::{Decision, Evidence, EvidenceVerifier, ResourceId, Scope};
use id_core::residency_inventory::{Inventory, admit_work_submission};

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
fn unscoped_work_submission_allows_without_inventory() {
    let inv = Inventory::new();
    let host = ResourceId(String::from("unrecorded-host"));
    assert_eq!(
        admit_work_submission(&inv, &Scope::Unscoped, &host, 0, &DenyAllVerifier),
        Decision::Allow
    );
}
