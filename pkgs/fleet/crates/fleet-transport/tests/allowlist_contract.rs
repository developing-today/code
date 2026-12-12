#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_transport::{Allowlist, BindingState, BuildError, Decision, Enrollment, RefusalReason};

#[test]
fn allowlist_build_validation_and_authorization_decisions() {
    assert!(matches!(
        Allowlist::from_enrollments(vec![Enrollment {
            node_id: "".to_owned(),
            agent_class: "worker".to_owned(),
            alpns: vec!["fleet/1".to_owned()],
            state: BindingState::Active,
        }]),
        Err(BuildError::EmptyNodeId)
    ));

    let mut allowlist = Allowlist::from_enrollments(vec![
        Enrollment {
            node_id: "node-1".to_owned(),
            agent_class: "worker".to_owned(),
            alpns: vec!["fleet/1".to_owned()],
            state: BindingState::Active,
        },
        Enrollment {
            node_id: "node-2".to_owned(),
            agent_class: "worker".to_owned(),
            alpns: vec!["fleet/1".to_owned()],
            state: BindingState::Revoked,
        },
    ])
    .unwrap();
    assert_eq!(allowlist.len(), 2);
    assert!(!allowlist.is_empty());

    assert!(matches!(
        allowlist.authorize("node-1", "fleet/1"),
        Decision::Allowed { ref agent_class } if agent_class == "worker"
    ));
    assert!(matches!(
        allowlist.authorize("node-1", "other/1"),
        Decision::Refused {
            reason: RefusalReason::AlpnNotEnrolled
        }
    ));
    assert!(matches!(
        allowlist.authorize("node-2", "fleet/1"),
        Decision::Refused {
            reason: RefusalReason::RevokedNodeId
        }
    ));
    assert!(matches!(
        allowlist.authorize("node-missing", "fleet/1"),
        Decision::Refused {
            reason: RefusalReason::UnknownNodeId
        }
    ));

    assert_eq!(allowlist.refusals().len(), 3);
    let drained = allowlist.drain_refusals();
    assert_eq!(drained.len(), 3);
    assert!(allowlist.refusals().is_empty());
}
