#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_core::custody::{CUSTODY_STATES, CustodyState};
use id_core::existence_receipt::{TAG_ACCEPTED, TAG_RETAINED_UNTIL};

#[test]
fn custody_state_wire_round_trip_and_fail_closed_parsing() {
    assert_eq!(CUSTODY_STATES.len(), 4);
    assert_eq!(CustodyState::Saved.as_wire(), "saved");
    assert_eq!(CustodyState::Pending.as_wire(), "pending");
    assert_eq!(CustodyState::Accepted.as_wire(), "accepted");
    assert_eq!(CustodyState::RetainedUntil.as_wire(), "retained-until");

    for state in CUSTODY_STATES {
        assert_eq!(CustodyState::from_wire(state.as_wire()), Some(state));
    }
    assert_eq!(CustodyState::from_wire("retained_until"), None);
    assert_eq!(CustodyState::from_wire("SAVED"), None);
    assert_eq!(CustodyState::from_wire(""), None);
}

#[test]
fn custody_state_receipt_kind_mapping() {
    assert_eq!(
        CustodyState::from_receipt_kind(TAG_ACCEPTED),
        Some(CustodyState::Accepted)
    );
    assert_eq!(
        CustodyState::from_receipt_kind(TAG_RETAINED_UNTIL),
        Some(CustodyState::RetainedUntil)
    );
    assert_eq!(CustodyState::from_receipt_kind(0), None);
    assert_eq!(CustodyState::from_receipt_kind(99), None);
}
