//! Custody oracle: `TAG_VERIFIED_PRESENT` does not map to custody.
//!
//! Refs #10192

use id_core::custody::CustodyState;
use id_core::existence_receipt::TAG_VERIFIED_PRESENT;

#[test]
fn verified_present_tag_never_maps_to_custody_state() {
    assert_eq!(CustodyState::from_receipt_kind(TAG_VERIFIED_PRESENT), None);
}
