//! Contract tests pinning `id_caps::constitution_workflow` (`Appeal` and
//! `PreApprovalQueue`) against `WANTS_PROTOCOL.md` drift (#20792, #20785,
//! #28216, #21495).
//!
//! `pkgs/id/crates/id-caps/src/constitution_workflow.rs` implements the pure
//! governance state machines for community appeals and opt-in pre-approval
//! queues, but `WANTS_PROTOCOL.md` currently contains zero references to it.
//! This standalone, file-disjoint integration suite pins the authority split,
//! inclusive window boundaries, level escalation, distinct-reviewer counting,
//! fail-closed error classes, and `snake_case` JSON wire representations.

use id_caps::constitution::{Authority, Charter, Power};
use id_caps::constitution_workflow::{
    Appeal, AppealError, AppealStatus, AppealedDecision, PreApprovalQueue, QueueError, QueueState,
};

fn invalid_charter() -> Charter {
    Charter {
        appeal_levels: 0,
        ..Charter::default()
    }
}

#[test]
fn appeal_authority_split_allows_only_community_powers_across_all_18_powers() -> Result<(), String>
{
    let charter = Charter::default();
    let mut community_count = 0usize;
    let mut admin_count = 0usize;
    let mut host_count = 0usize;
    let mut invariant_count = 0usize;

    for power in Power::ALL {
        let decision = AppealedDecision {
            power,
            decided_at_ms: 10_000,
        };
        let outcome = Appeal::file(&charter, decision, 10_000);
        match power.authority() {
            Authority::Community => {
                community_count += 1;
                let appeal = outcome.map_err(|err| {
                    format!("community power {power:?} must be appealable: {err}")
                })?;
                assert_eq!(appeal.decision(), decision);
                assert_eq!(appeal.filed_at_ms(), 10_000);
                assert_eq!(appeal.status(), AppealStatus::Open { level: 1 });
            }
            Authority::WorldAdmin => {
                admin_count += 1;
                match outcome {
                    Err(err) => {
                        assert_eq!(err, AppealError::AdminDecision);
                        assert_eq!(err.class(), "admin_decision");
                        assert!(!err.to_string().is_empty());
                    }
                    Ok(appeal) => {
                        return Err(format!(
                            "admin power {power:?} must not be appealable, got {appeal:?}"
                        ));
                    }
                }
            }
            Authority::HostOperator => {
                host_count += 1;
                match outcome {
                    Err(err) => {
                        assert_eq!(err, AppealError::HostDecision);
                        assert_eq!(err.class(), "host_decision");
                        assert!(!err.to_string().is_empty());
                    }
                    Ok(appeal) => {
                        return Err(format!(
                            "host power {power:?} must not be appealable, got {appeal:?}"
                        ));
                    }
                }
            }
            Authority::Invariant => {
                invariant_count += 1;
                match outcome {
                    Err(err) => {
                        assert_eq!(err, AppealError::InvariantDecision);
                        assert_eq!(err.class(), "invariant_decision");
                        assert!(!err.to_string().is_empty());
                    }
                    Ok(appeal) => {
                        return Err(format!(
                            "invariant power {power:?} must not be appealable, got {appeal:?}"
                        ));
                    }
                }
            }
        }
    }

    assert_eq!(community_count, 7);
    assert_eq!(admin_count, 5);
    assert_eq!(host_count, 3);
    assert_eq!(invariant_count, 3);
    assert_eq!(
        community_count + admin_count + host_count + invariant_count,
        Power::ALL.len()
    );
    Ok(())
}

#[test]
fn appeal_window_boundaries_and_saturating_deadline_are_fail_closed() -> Result<(), String> {
    let charter = Charter::default();
    let decided_at = 5_000u64;
    let decision = AppealedDecision {
        power: Power::ContentRules,
        decided_at_ms: decided_at,
    };

    // Inclusive lower bound: now_ms == decided_at_ms.
    assert!(Appeal::file(&charter, decision, decided_at).is_ok());

    // Inclusive upper bound: now_ms == decided_at_ms + appeal_window_ms.
    let deadline = decided_at.saturating_add(charter.appeal_window_ms);
    assert!(Appeal::file(&charter, decision, deadline).is_ok());

    // Strictly before decision: OutsideWindow.
    match Appeal::file(&charter, decision, decided_at - 1) {
        Err(err) => {
            assert_eq!(err, AppealError::OutsideWindow);
            assert_eq!(err.class(), "outside_window");
            assert!(!err.to_string().is_empty());
        }
        Ok(appeal) => return Err(format!("expected OutsideWindow, got {appeal:?}")),
    }

    // Strictly past deadline: OutsideWindow.
    match Appeal::file(&charter, decision, deadline + 1) {
        Err(err) => {
            assert_eq!(err, AppealError::OutsideWindow);
            assert_eq!(err.class(), "outside_window");
        }
        Ok(appeal) => return Err(format!("expected OutsideWindow, got {appeal:?}")),
    }

    // Saturating addition near u64::MAX must not wrap around.
    let near_max = AppealedDecision {
        power: Power::Appeals,
        decided_at_ms: u64::MAX - 10,
    };
    assert!(Appeal::file(&charter, near_max, u64::MAX).is_ok());
    assert_eq!(
        Appeal::file(&charter, near_max, u64::MAX - 11),
        Err(AppealError::OutsideWindow)
    );
    Ok(())
}

#[test]
fn appeal_escalation_reversal_terminal_states_and_invalid_charter_rejection() -> Result<(), String>
{
    let charter = Charter {
        appeal_levels: 3,
        ..Charter::default()
    };
    let decision = AppealedDecision {
        power: Power::ModeratorSets,
        decided_at_ms: 1_000,
    };

    // Escalate through 3 levels to terminal Upheld.
    let mut appeal = Appeal::file(&charter, decision, 1_500)
        .map_err(|err| format!("unexpected error: {err}"))?;
    assert_eq!(appeal.status(), AppealStatus::Open { level: 1 });
    assert_eq!(
        appeal.decide(&charter, false),
        Ok(AppealStatus::Open { level: 2 })
    );
    assert_eq!(
        appeal.decide(&charter, false),
        Ok(AppealStatus::Open { level: 3 })
    );
    assert_eq!(appeal.decide(&charter, false), Ok(AppealStatus::Upheld));
    assert_eq!(appeal.status(), AppealStatus::Upheld);

    // Further decisions after Upheld fail closed with AlreadyClosed.
    match appeal.decide(&charter, true) {
        Err(err) => {
            assert_eq!(err, AppealError::AlreadyClosed);
            assert_eq!(err.class(), "already_closed");
            assert!(!err.to_string().is_empty());
        }
        Ok(status) => return Err(format!("expected AlreadyClosed, got {status:?}")),
    }

    // Reversal at an intermediate level is terminal.
    let mut rev_appeal = Appeal::file(&charter, decision, 1_500)
        .map_err(|err| format!("unexpected error: {err}"))?;
    assert_eq!(
        rev_appeal.decide(&charter, false),
        Ok(AppealStatus::Open { level: 2 })
    );
    assert_eq!(
        rev_appeal.decide(&charter, true),
        Ok(AppealStatus::Reversed)
    );
    assert_eq!(
        rev_appeal.decide(&charter, false),
        Err(AppealError::AlreadyClosed)
    );

    // Invalid charter fails closed on both file() and decide().
    let bad = invalid_charter();
    match Appeal::file(&bad, decision, 1_000) {
        Err(err @ AppealError::Charter(_)) => {
            assert_eq!(err.class(), "charter");
            assert!(!err.to_string().is_empty());
        }
        other => return Err(format!("expected AppealError::Charter, got {other:?}")),
    }
    let mut open_appeal = Appeal::file(&charter, decision, 1_000)
        .map_err(|err| format!("unexpected error: {err}"))?;
    match open_appeal.decide(&bad, false) {
        Err(err @ AppealError::Charter(_)) => {
            assert_eq!(err.class(), "charter");
        }
        other => {
            return Err(format!(
                "expected AppealError::Charter on decide, got {other:?}"
            ));
        }
    }
    Ok(())
}

#[test]
fn pre_approval_queue_bypass_mode_publishes_directly_and_rejects_review_actions() {
    let charter = Charter::default();
    assert!(!charter.pre_approval);

    let mut queue = PreApprovalQueue::new();
    assert_eq!(queue.state(42), None);
    assert!(!queue.is_published(42));

    assert_eq!(
        queue.submit(&charter, 42),
        Ok(QueueState::PublishedDirectly)
    );
    assert_eq!(queue.state(42), Some(QueueState::PublishedDirectly));
    assert!(queue.is_published(42));

    // Duplicate submission is refused.
    assert_eq!(
        queue.submit(&charter, 42),
        Err(QueueError::DuplicateSubmission)
    );

    // Direct publications cannot be approved or rejected after the fact.
    assert_eq!(
        queue.approve(&charter, 42, "mod-1"),
        Err(QueueError::NotQueued)
    );
    assert_eq!(queue.reject(42, "mod-1"), Err(QueueError::NotQueued));
}

#[test]
fn pre_approval_queue_distinct_reviewers_and_terminal_rejection_invariants() {
    let charter = Charter {
        pre_approval: true,
        pre_approval_reviewers: 3,
        ..Charter::default()
    };

    let mut queue = PreApprovalQueue::new();
    assert_eq!(
        queue.submit(&charter, 100),
        Ok(QueueState::Queued {
            approvals: 0,
            required: 3,
        })
    );
    assert!(!queue.is_published(100));

    // Repeated approvals from the same reviewer count only once.
    assert_eq!(
        queue.approve(&charter, 100, "alice"),
        Ok(QueueState::Queued {
            approvals: 1,
            required: 3,
        })
    );
    assert_eq!(
        queue.approve(&charter, 100, "alice"),
        Ok(QueueState::Queued {
            approvals: 1,
            required: 3,
        })
    );
    assert_eq!(
        queue.approve(&charter, 100, "bob"),
        Ok(QueueState::Queued {
            approvals: 2,
            required: 3,
        })
    );
    assert!(!queue.is_published(100));

    // Third distinct reviewer publishes the submission.
    assert_eq!(
        queue.approve(&charter, 100, "carol"),
        Ok(QueueState::Published)
    );
    assert!(queue.is_published(100));
    assert_eq!(queue.state(100), Some(QueueState::Published));

    // Terminal Published state refuses further approvals or rejections.
    assert_eq!(
        queue.approve(&charter, 100, "dave"),
        Err(QueueError::NotQueued)
    );
    assert_eq!(queue.reject(100, "dave"), Err(QueueError::NotQueued));

    // Rejection from Queued is terminal and never published.
    assert_eq!(
        queue.submit(&charter, 200),
        Ok(QueueState::Queued {
            approvals: 0,
            required: 3,
        })
    );
    assert_eq!(
        queue.approve(&charter, 200, "alice"),
        Ok(QueueState::Queued {
            approvals: 1,
            required: 3,
        })
    );
    assert_eq!(queue.reject(200, "bob"), Ok(QueueState::Rejected));
    assert!(!queue.is_published(200));
    assert_eq!(queue.state(200), Some(QueueState::Rejected));
    assert_eq!(
        queue.approve(&charter, 200, "carol"),
        Err(QueueError::NotQueued)
    );
    assert_eq!(queue.reject(200, "carol"), Err(QueueError::NotQueued));
}

#[test]
fn pre_approval_queue_error_classes_and_invalid_charter_guards() -> Result<(), String> {
    let charter = Charter {
        pre_approval: true,
        pre_approval_reviewers: 2,
        ..Charter::default()
    };

    let mut queue = PreApprovalQueue::new();
    let bad_charter = Charter {
        pre_approval: true,
        pre_approval_reviewers: 0,
        ..Charter::default()
    };

    // Charter error on submit.
    match queue.submit(&bad_charter, 1) {
        Err(err @ QueueError::Charter(_)) => {
            assert_eq!(err.class(), "charter");
            assert!(!err.to_string().is_empty());
        }
        other => return Err(format!("expected QueueError::Charter, got {other:?}")),
    }

    assert!(queue.submit(&charter, 1).is_ok());

    // Charter error on approve.
    match queue.approve(&bad_charter, 1, "alice") {
        Err(err @ QueueError::Charter(_)) => {
            assert_eq!(err.class(), "charter");
        }
        other => {
            return Err(format!(
                "expected QueueError::Charter on approve, got {other:?}"
            ));
        }
    }

    // DuplicateSubmission, UnknownSubmission, EmptyReviewer, NotQueued classes.
    let cases = [
        (queue.submit(&charter, 1), "duplicate_submission"),
        (queue.approve(&charter, 999, "alice"), "unknown_submission"),
        (queue.reject(999, "alice"), "unknown_submission"),
        (queue.approve(&charter, 1, ""), "empty_reviewer"),
        (queue.reject(1, ""), "empty_reviewer"),
    ];
    for (outcome, expected_class) in cases {
        match outcome {
            Err(err) => {
                assert_eq!(err.class(), expected_class);
                assert!(!err.to_string().is_empty());
            }
            Ok(state) => {
                return Err(format!(
                    "expected error class {expected_class}, got {state:?}"
                ));
            }
        }
    }

    assert_eq!(queue.reject(1, "alice"), Ok(QueueState::Rejected));
    match queue.approve(&charter, 1, "bob") {
        Err(err) => {
            assert_eq!(err, QueueError::NotQueued);
            assert_eq!(err.class(), "not_queued");
            assert!(!err.to_string().is_empty());
        }
        Ok(state) => return Err(format!("expected NotQueued, got {state:?}")),
    }
    Ok(())
}

#[test]
fn appeal_and_queue_wire_serde_roundtrip_preserves_snake_case_tags() -> Result<(), String> {
    let charter = Charter {
        pre_approval: true,
        pre_approval_reviewers: 2,
        ..Charter::default()
    };

    let decision = AppealedDecision {
        power: Power::ContentRules,
        decided_at_ms: 12_345,
    };
    let appeal = Appeal::file(&charter, decision, 12_500)
        .map_err(|err| format!("unexpected file error: {err}"))?;

    let appeal_json =
        serde_json::to_string(&appeal).map_err(|err| format!("serialize Appeal failed: {err}"))?;
    assert!(appeal_json.contains("\"open\""));
    let decoded_appeal: Appeal = serde_json::from_str(&appeal_json)
        .map_err(|err| format!("deserialize Appeal failed: {err}"))?;
    assert_eq!(decoded_appeal, appeal);

    // Verify snake_case wire tags for AppealStatus terminal variants.
    assert_eq!(
        serde_json::to_string(&AppealStatus::Reversed)
            .ok()
            .as_deref(),
        Some("\"reversed\"")
    );
    assert_eq!(
        serde_json::to_string(&AppealStatus::Upheld).ok().as_deref(),
        Some("\"upheld\"")
    );

    // Verify snake_case wire tags for QueueState variants and full queue round-trip.
    assert_eq!(
        serde_json::to_string(&QueueState::PublishedDirectly)
            .ok()
            .as_deref(),
        Some("\"published_directly\"")
    );
    assert_eq!(
        serde_json::to_string(&QueueState::Published)
            .ok()
            .as_deref(),
        Some("\"published\"")
    );
    assert_eq!(
        serde_json::to_string(&QueueState::Rejected).ok().as_deref(),
        Some("\"rejected\"")
    );

    let mut queue = PreApprovalQueue::new();
    assert!(queue.submit(&charter, 10).is_ok());
    assert!(queue.approve(&charter, 10, "mod-a").is_ok());
    let queue_json = serde_json::to_string(&queue)
        .map_err(|err| format!("serialize PreApprovalQueue failed: {err}"))?;
    assert!(queue_json.contains("\"queued\""));
    let decoded_queue: PreApprovalQueue = serde_json::from_str(&queue_json)
        .map_err(|err| format!("deserialize PreApprovalQueue failed: {err}"))?;
    assert_eq!(decoded_queue, queue);
    assert_eq!(
        decoded_queue.state(10),
        Some(QueueState::Queued {
            approvals: 1,
            required: 2,
        })
    );
    Ok(())
}
