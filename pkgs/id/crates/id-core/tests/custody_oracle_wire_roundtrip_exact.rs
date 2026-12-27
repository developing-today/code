//! Custody oracle: exact wire round-trip.
//!
//! Refs #10192

use id_core::custody::{CUSTODY_STATES, CustodyState};

#[test]
fn every_custody_state_roundtrips_through_wire_text() {
    for state in CUSTODY_STATES {
        assert_eq!(CustodyState::from_wire(state.as_wire()), Some(state));
    }
}
