//! Custody oracle: uppercase, whitespace, and empty strings fail closed.
//!
//! Refs #10192

use id_core::custody::CustodyState;

#[test]
fn case_and_whitespace_variants_fail_closed() {
    for word in ["", "Saved", "PENDING", " accepted", "retained-until "] {
        assert_eq!(CustodyState::from_wire(word), None, "{word:?}");
    }
}
