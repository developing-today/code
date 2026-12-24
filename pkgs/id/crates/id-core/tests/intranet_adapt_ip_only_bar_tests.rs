#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::boundary::FailureBehaviour;
use id_core::boundary_surfaces::FrameworkOutcome;
use id_core::intranet::{NetworkMechanism, PredicateResult, adapt};
use id_core::residency::{DenyReason, Plane};

#[test]
fn adapt_maps_satisfied_to_allow_and_non_ip_adverse_directly() {
    let sat = PredicateResult::Satisfied {
        mechanism: NetworkMechanism::SourceIp,
    };
    assert_eq!(
        adapt(&sat, FailureBehaviour::Deny, true),
        FrameworkOutcome::Allow
    );

    let unsat = PredicateResult::Unsatisfied {
        reason: "outside".to_string(),
    };
    assert_eq!(
        adapt(&unsat, FailureBehaviour::Deny, false),
        FrameworkOutcome::Deny {
            placement: vec![DenyReason::OutOfPolicy(Plane::Transport)],
            assurance: Vec::new(),
        }
    );
    let indet = PredicateResult::Indeterminate {
        reason: "none".to_string(),
    };
    assert_eq!(
        adapt(&indet, FailureBehaviour::Quarantine, false),
        FrameworkOutcome::Quarantine {
            placement: vec![DenyReason::NoEvidence(Plane::Transport)],
            assurance: Vec::new(),
        }
    );
}

#[test]
fn adapt_enforces_ip_only_downgrade_bar() {
    let unsat = PredicateResult::Unsatisfied {
        reason: "bad ip".to_string(),
    };
    assert!(matches!(
        adapt(&unsat, FailureBehaviour::Deny, true),
        FrameworkOutcome::Warn { .. }
    ));
    assert!(matches!(
        adapt(&unsat, FailureBehaviour::Quarantine, true),
        FrameworkOutcome::StepUp { .. }
    ));
    assert!(matches!(
        adapt(&unsat, FailureBehaviour::Warn, true),
        FrameworkOutcome::Warn { .. }
    ));
    assert!(matches!(
        adapt(&unsat, FailureBehaviour::StepUp, true),
        FrameworkOutcome::StepUp { .. }
    ));
}
