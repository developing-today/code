//! Custody oracle: `TAG_RETAINED_UNTIL` receipt kind mapping.
//!
//! Refs #10192

use id_core::custody::CustodyState;
use id_core::existence_receipt::TAG_RETAINED_UNTIL;

#[test]
fn retained_until_receipt_tag_maps_to_retained_until_custody() {
    assert_eq!(
        CustodyState::from_receipt_kind(TAG_RETAINED_UNTIL),
        Some(CustodyState::RetainedUntil)
    );
}
