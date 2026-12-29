//! Custody oracle: verbatim wire names.
//!
//! Refs #10192

use id_core::custody::CUSTODY_STATES;

#[test]
fn custody_wire_names_match_contract_verbatim() {
    let words: Vec<&str> = CUSTODY_STATES.iter().map(|s| s.as_wire()).collect();
    assert_eq!(words, ["saved", "pending", "accepted", "retained-until"]);
}
