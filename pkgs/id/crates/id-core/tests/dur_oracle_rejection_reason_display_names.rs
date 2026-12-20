//! Rejection reason oracle: canonical Display names.
//!
//! Refs #10192

use id_core::rejection::Reason;

#[test]
fn rejection_reasons_format_to_canonical_design_words() {
    assert_eq!(Reason::Voided.to_string(), "voided");
    assert_eq!(Reason::Waiting.to_string(), "waiting");
    assert_eq!(Reason::Frozen.to_string(), "frozen");
}
