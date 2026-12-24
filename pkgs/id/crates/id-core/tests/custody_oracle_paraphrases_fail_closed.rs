//! Custody oracle: paraphrases fail closed.
//!
//! Refs #10192

use id_core::custody::CustodyState;

#[test]
fn paraphrases_and_underscores_return_none() {
    for word in [
        "stored",
        "delivered",
        "held",
        "retained",
        "retained_until",
        "verified_present",
    ] {
        assert_eq!(CustodyState::from_wire(word), None, "{word}");
    }
}
