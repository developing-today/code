//! Cross-module property-based tests for `constitution_workflow` and `constitution` (074644z).
//!
//! Covers:
//! - `constitution::Power::ALL` exhaustive authority partitioning, `Threshold::met_by`
//!   overflow-free `u128` arithmetic across full `u64` tallies, and `Charter::validate` bounds.
//! - `constitution::ratify` authority precedence (`Invariant` -> `Forbidden`, `HostOperator` ->
//!   `HostOnly`), notice-period gating, amendment charter validation, and old-charter delay
//!   enforcement.
//! - `constitution_workflow::Appeal` authority gating, appeal-window boundary checks, level
//!   escalation up to `charter.appeal_levels`, terminal `Reversed`/`Upheld` states, and serde
//!   round-trips.
//! - `constitution_workflow::PreApprovalQueue` bypass honesty when `pre_approval == false`,
//!   distinct-reviewer deduplication, terminal `Published`/`Rejected` transitions, and error
//!   class stability.

use id_caps::constitution::{
    Authority, Charter, ConstitutionError, MAX_APPEAL_LEVELS, MAX_PERIOD_MS,
    MAX_PRE_APPROVAL_REVIEWERS, Outcome, Power, Proposal, Tally, Threshold, ratify,
};
use id_caps::constitution_workflow::{
    Appeal, AppealError, AppealStatus, AppealedDecision, PreApprovalQueue, QueueError, QueueState,
};
use proptest::prelude::*;

fn arb_power() -> impl Strategy<Value = Power> {
    (0usize..Power::ALL.len()).prop_map(|i| Power::ALL[i])
}

fn arb_valid_charter() -> impl Strategy<Value = Charter> {
    // Nested tuples: the pinned proptest implements Strategy for tuples
    // of up to 12 elements, so the 13 inputs are split 7 + 6.
    (
        (
            1u8..=100,
            51u8..=100,
            0u8..=100,
            0u8..=100,
            0u64..=MAX_PERIOD_MS,
            0u64..=MAX_PERIOD_MS,
            1u8..=MAX_APPEAL_LEVELS,
        ),
        (
            0u64..=MAX_PERIOD_MS,
            0u64..=MAX_PERIOD_MS,
            1u8..=100,
            51u8..=100,
            any::<bool>(),
            1u8..=MAX_PRE_APPROVAL_REVIEWERS,
        ),
    )
        .prop_map(
            |(
                (ord_q, ord_a, dq, da, notice_ms, amendment_delay_ms, appeal_levels),
                (
                    appeal_window_ms,
                    moderator_term_ms,
                    rec_q,
                    rec_a,
                    pre_approval,
                    pre_approval_reviewers,
                ),
            )| {
                let amend_q = ord_q.saturating_add(dq).min(100);
                let amend_a = ord_a.saturating_add(da).min(100);
                Charter {
                    ordinary: Threshold {
                        quorum_percent: ord_q,
                        approve_percent: ord_a,
                    },
                    amendment: Threshold {
                        quorum_percent: amend_q,
                        approve_percent: amend_a,
                    },
                    notice_ms,
                    amendment_delay_ms,
                    appeal_levels,
                    appeal_window_ms,
                    moderator_term_ms,
                    recall: Threshold {
                        quorum_percent: rec_q,
                        approve_percent: rec_a,
                    },
                    pre_approval,
                    pre_approval_reviewers,
                }
            },
        )
}

proptest! {
    #[test]
    fn valid_charters_validate_and_roundtrip_json(charter in arb_valid_charter()) {
        prop_assert_eq!(charter.validate(), Ok(()));
        let json = serde_json::to_string(&charter);
        prop_assert!(json.is_ok());
        if let Ok(s) = json {
            let back: Result<Charter, _> = serde_json::from_str(&s);
            prop_assert_eq!(back.ok(), Some(charter));
        }
    }

    #[test]
    fn threshold_met_by_is_overflow_free_and_respects_cast_bound(
        quorum_percent in 1u8..=100,
        approve_percent in 51u8..=100,
        eligible in any::<u64>(),
        approve in any::<u64>(),
        reject in any::<u64>(),
    ) {
        let th = Threshold {
            quorum_percent,
            approve_percent,
        };
        let tally = Tally {
            eligible,
            approve,
            reject,
        };
        let met = th.met_by(tally);
        let cast = u128::from(approve) + u128::from(reject);
        if eligible == 0 || cast > u128::from(eligible) {
            prop_assert!(!met);
        }
        if eligible > 0 && approve == eligible && reject == 0 {
            prop_assert!(met);
        }
    }

    #[test]
    fn ratify_enforces_authority_split_notice_and_amendment_delay(
        charter in arb_valid_charter(),
        next_charter in arb_valid_charter(),
        power in arb_power(),
        opened_at_ms in 0u64..1_000_000_000,
        elapsed_ms in 0u64..=MAX_PERIOD_MS,
    ) {
        let amended = if power == Power::AmendCharter {
            Some(next_charter)
        } else {
            None
        };
        let proposal = Proposal {
            power,
            opened_at_ms,
            amended,
        };
        let unanimous = Tally {
            eligible: 100,
            approve: 100,
            reject: 0,
        };
        let now_ms = opened_at_ms.saturating_add(elapsed_ms);
        let outcome = ratify(&charter, &proposal, unanimous, now_ms);
        prop_assert!(outcome.is_ok());
        if let Ok(out) = outcome {
            match power.authority() {
                Authority::Invariant => prop_assert_eq!(out, Outcome::Forbidden),
                Authority::HostOperator => prop_assert_eq!(out, Outcome::HostOnly),
                Authority::WorldAdmin => {
                    let until_ms = opened_at_ms.saturating_add(charter.notice_ms);
                    if now_ms < until_ms {
                        prop_assert_eq!(out, Outcome::NoticePending { until_ms });
                    } else {
                        prop_assert_eq!(out, Outcome::AwaitsAdmin);
                    }
                }
                Authority::Community => {
                    let until_ms = opened_at_ms.saturating_add(charter.notice_ms);
                    if now_ms < until_ms {
                        prop_assert_eq!(out, Outcome::NoticePending { until_ms });
                    } else if power == Power::AmendCharter {
                        prop_assert_eq!(
                            out,
                            Outcome::Effective {
                                effective_at_ms: now_ms.saturating_add(charter.amendment_delay_ms),
                            }
                        );
                    } else {
                        prop_assert_eq!(out, Outcome::Effective { effective_at_ms: now_ms });
                    }
                }
            }
        }

        // Mismatched amendment payload must fail with AmendmentMismatch.
        let bad_proposal = Proposal {
            power,
            opened_at_ms,
            amended: if power == Power::AmendCharter {
                None
            } else {
                Some(Charter::default())
            },
        };
        prop_assert_eq!(
            ratify(&charter, &bad_proposal, unanimous, now_ms),
            Err(ConstitutionError::AmendmentMismatch)
        );
    }

    #[test]
    fn appeal_workflow_enforces_authority_window_and_level_escalation(
        charter in arb_valid_charter(),
        power in arb_power(),
        decided_at_ms in 1_000u64..1_000_000_000,
        offset_ms in 0u64..=MAX_PERIOD_MS,
        reverse_at in 0u8..=MAX_APPEAL_LEVELS,
    ) {
        let decision = AppealedDecision {
            power,
            decided_at_ms,
        };
        let now_ms = decided_at_ms.saturating_add(offset_ms);
        let filed = Appeal::file(&charter, decision, now_ms);
        match power.authority() {
            Authority::HostOperator => {
                prop_assert_eq!(filed, Err(AppealError::HostDecision));
                prop_assert_eq!(AppealError::HostDecision.class(), "host_decision");
            }
            Authority::WorldAdmin => {
                prop_assert_eq!(filed, Err(AppealError::AdminDecision));
                prop_assert_eq!(AppealError::AdminDecision.class(), "admin_decision");
            }
            Authority::Invariant => {
                prop_assert_eq!(filed, Err(AppealError::InvariantDecision));
                prop_assert_eq!(AppealError::InvariantDecision.class(), "invariant_decision");
            }
            Authority::Community => {
                let deadline = decided_at_ms.saturating_add(charter.appeal_window_ms);
                if now_ms > deadline {
                    prop_assert_eq!(filed, Err(AppealError::OutsideWindow));
                } else {
                    prop_assert!(filed.is_ok());
                    if let Ok(mut appeal) = filed {
                        prop_assert_eq!(appeal.decision(), decision);
                        prop_assert_eq!(appeal.filed_at_ms(), now_ms);
                        prop_assert_eq!(appeal.status(), AppealStatus::Open { level: 1 });
                        for step in 1..=charter.appeal_levels {
                            let should_reverse = reverse_at == step;
                            let next = appeal.decide(&charter, should_reverse);
                            if should_reverse {
                                prop_assert_eq!(next, Ok(AppealStatus::Reversed));
                                prop_assert_eq!(
                                    appeal.decide(&charter, false),
                                    Err(AppealError::AlreadyClosed)
                                );
                                break;
                            } else if step == charter.appeal_levels {
                                prop_assert_eq!(next, Ok(AppealStatus::Upheld));
                                prop_assert_eq!(
                                    appeal.decide(&charter, true),
                                    Err(AppealError::AlreadyClosed)
                                );
                            } else {
                                prop_assert_eq!(next, Ok(AppealStatus::Open { level: step + 1 }));
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn pre_approval_queue_deduplicates_reviewers_and_respects_opt_in(
        mut charter in arb_valid_charter(),
        sub_id in any::<u64>(),
        reviewers in prop::collection::vec("[a-z]{3,8}", 1..20),
        reject_first in any::<bool>(),
    ) {
        let mut queue = PreApprovalQueue::new();
        let submitted = queue.submit(&charter, sub_id);
        prop_assert!(submitted.is_ok());
        // Duplicate submission is always refused.
        prop_assert_eq!(
            queue.submit(&charter, sub_id),
            Err(QueueError::DuplicateSubmission)
        );

        if !charter.pre_approval {
            prop_assert_eq!(submitted, Ok(QueueState::PublishedDirectly));
            prop_assert!(queue.is_published(sub_id));
            prop_assert_eq!(
                queue.approve(&charter, sub_id, "alice"),
                Err(QueueError::NotQueued)
            );
        } else {
            prop_assert_eq!(
                submitted,
                Ok(QueueState::Queued {
                    approvals: 0,
                    required: charter.pre_approval_reviewers,
                })
            );
            prop_assert!(!queue.is_published(sub_id));
            prop_assert_eq!(
                queue.approve(&charter, sub_id, ""),
                Err(QueueError::EmptyReviewer)
            );

            if reject_first {
                prop_assert_eq!(queue.reject(sub_id, "mod1"), Ok(QueueState::Rejected));
                prop_assert!(!queue.is_published(sub_id));
                prop_assert_eq!(
                    queue.approve(&charter, sub_id, "mod2"),
                    Err(QueueError::NotQueued)
                );
            } else {
                let mut distinct = std::collections::BTreeSet::new();
                for rev in &reviewers {
                    if queue.is_published(sub_id) {
                        prop_assert_eq!(
                            queue.approve(&charter, sub_id, rev),
                            Err(QueueError::NotQueued)
                        );
                        break;
                    }
                    distinct.insert(rev.clone());
                    let st = queue.approve(&charter, sub_id, rev);
                    if distinct.len() >= usize::from(charter.pre_approval_reviewers) {
                        prop_assert_eq!(st, Ok(QueueState::Published));
                        prop_assert!(queue.is_published(sub_id));
                    } else {
                        prop_assert_eq!(
                            st,
                            Ok(QueueState::Queued {
                                approvals: u8::try_from(distinct.len()).unwrap_or(u8::MAX),
                                required: charter.pre_approval_reviewers,
                            })
                        );
                    }
                }
            }
        }

        // Invalid charter (appeal_levels = 0) must be rejected by submit.
        charter.appeal_levels = 0;
        prop_assert_eq!(
            queue.submit(&charter, sub_id.wrapping_add(1)),
            Err(QueueError::Charter(ConstitutionError::BadAppealLevels))
        );
    }
}
