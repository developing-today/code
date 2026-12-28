//! Spec-derived test table for `id::rejection` (Refs #20793, #20785).

use std::collections::HashSet;

use id::rejection::Reason;

#[test]
fn rejection_reason_display_and_identity_table() {
    let cases: &[(Reason, &str)] = &[
        (Reason::Voided, "voided"),
        (Reason::Waiting, "waiting"),
        (Reason::Frozen, "frozen"),
    ];

    let mut seen = HashSet::new();
    for &(reason, expected_display) in cases {
        let copied: Reason = reason;
        assert_eq!(copied, reason);
        assert_eq!(reason.to_string(), expected_display);
        assert!(!format!("{reason:?}").is_empty());
        assert!(
            seen.insert(reason),
            "duplicate hash/eq for {expected_display}"
        );
    }
    assert_eq!(seen.len(), 3);
    assert_ne!(Reason::Voided, Reason::Waiting);
    assert_ne!(Reason::Waiting, Reason::Frozen);
    assert_ne!(Reason::Voided, Reason::Frozen);
}
