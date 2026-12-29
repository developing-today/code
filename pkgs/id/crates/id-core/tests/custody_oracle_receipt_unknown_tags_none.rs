//! Custody oracle: unknown receipt tags and `HashSet` distinctness.
//!
//! Refs #10192

use std::collections::HashSet;

use id_core::custody::{CUSTODY_STATES, CustodyState};

#[test]
fn unknown_tags_return_none_and_states_are_distinct_hash_keys() {
    assert_eq!(CustodyState::from_receipt_kind(0), None);
    assert_eq!(CustodyState::from_receipt_kind(4), None);
    assert_eq!(CustodyState::from_receipt_kind(u8::MAX), None);

    let set: HashSet<CustodyState> = CUSTODY_STATES.into_iter().collect();
    assert_eq!(set.len(), 4);
}
