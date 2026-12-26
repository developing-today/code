//! Custody oracle: `TAG_ACCEPTED` receipt kind mapping.
//!
//! Refs #10192

use id_core::custody::CustodyState;
use id_core::existence_receipt::TAG_ACCEPTED;

#[test]
fn accepted_receipt_tag_maps_to_accepted_custody() {
    assert_eq!(
        CustodyState::from_receipt_kind(TAG_ACCEPTED),
        Some(CustodyState::Accepted)
    );
}
