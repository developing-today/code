#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::boundary_surfaces::FrameworkOutcome;

#[test]
fn framework_outcome_is_allow_and_names_match_contract() {
    let allow = FrameworkOutcome::Allow;
    let warn = FrameworkOutcome::Warn {
        placement: vec![],
        assurance: vec![],
    };
    let step_up = FrameworkOutcome::StepUp {
        placement: vec![],
        assurance: vec![],
    };
    let quarantine = FrameworkOutcome::Quarantine {
        placement: vec![],
        assurance: vec![],
    };
    let deny = FrameworkOutcome::Deny {
        placement: vec![],
        assurance: vec![],
    };

    assert!(allow.is_allow());
    assert!(warn.is_allow());
    assert!(!step_up.is_allow());
    assert!(!quarantine.is_allow());
    assert!(!deny.is_allow());

    assert_eq!(allow.name(), "allow");
    assert_eq!(warn.name(), "warn");
    assert_eq!(step_up.name(), "step_up");
    assert_eq!(quarantine.name(), "quarantine");
    assert_eq!(deny.name(), "deny");
}
