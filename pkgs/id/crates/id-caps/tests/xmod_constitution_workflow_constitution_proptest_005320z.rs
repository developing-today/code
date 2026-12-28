//! Cross-module property-based tests for `constitution_workflow` and `constitution`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): 2026-12-27T00:53:20Z
//! - Timestamp (America/Chicago): 2026-12-26T18:53:20-06:00
//! - Randomization seed: `Gemini|2026-12-27T00:53:20Z|2026-12-26T18:53:20-06:00`
//! - Refs: #4403, #25105

use id_caps::constitution::{
    Authority, Charter, MAX_APPEAL_LEVELS, MAX_PERIOD_MS, MAX_PRE_APPROVAL_REVIEWERS, Outcome,
    Power, Proposal, Tally, Threshold, ratify,
};
use id_caps::constitution_workflow::{
    Appeal, AppealError, AppealStatus, AppealedDecision, PreApprovalQueue, QueueError, QueueState,
};
use proptest::prelude::*;

fn valid_charter_strategy() -> impl Strategy<Value = Charter> {
    // Nested tuples: the pinned proptest implements Strategy for tuples
    // of up to 12 elements, so the 13 inputs are split 7 + 6.
    (
        (
            1u8..=100,
            1u8..=100,
            0u8..=100,
            0u8..=100,
            1u64..=MAX_PERIOD_MS,
            1u64..=MAX_PERIOD_MS,
            1u8..=MAX_APPEAL_LEVELS,
        ),
        (
            1u64..=MAX_PERIOD_MS,
            1u64..=MAX_PERIOD_MS,
            1u8..=100,
            1u8..=100,
            any::<bool>(),
            1u8..=MAX_PRE_APPROVAL_REVIEWERS,
        ),
    )
        .prop_map(
            |(
                (
                    ord_q,
                    ord_a,
                    delta_q,
                    delta_a,
                    notice_ms,
                    amendment_delay_ms,
                    appeal_levels,
                ),
                (
                    appeal_window_ms,
                    moderator_term_ms,
                    rec_q,
                    rec_a,
                    pre_approval,
                    pre_approval_reviewers,
                ),
            )| {
                let ordinary = Threshold {
                    quorum_percent: ord_q,
                    approve_percent: ord_a,
                };
                let amendment = Threshold {
                    quorum_percent: ord_q.saturating_add(delta_q).min(100),
                    approve_percent: ord_a.saturating_add(delta_a).min(100),
                };
                let recall = Threshold {
                    quorum_percent: rec_q,
                    approve_percent: rec_a,
                };
                Charter {
                    ordinary,
                    amendment,
                    notice_ms,
                    amendment_delay_ms,
                    appeal_levels,
                    appeal_window_ms,
                    moderator_term_ms,
                    recall,
                    pre_approval,
                    pre_approval_reviewers: if pre_approval {
                        pre_approval_reviewers
                    } else {
                        0
                    },
                }
            },
        )
}

proptest! {
    #[test]
    fn prop_appeal_authority_partition_matches_constitution_ratify(
        charter in valid_charter_strategy(),
        power_idx in 0..Power::ALL.len(),
        decided_at_ms in 0u64..=1_000_000_000,
    ) {
        prop_assert!(charter.validate().is_ok());
        let power = Power::ALL[power_idx];
        let decision = AppealedDecision {
            power,
            decided_at_ms,
        };
        let filed = Appeal::file(&charter, decision, decided_at_ms);
        let now_after_notice = decided_at_ms.saturating_add(charter.notice_ms);
        let proposal = Proposal {
            power,
            opened_at_ms: decided_at_ms,
            amended: if power == Power::AmendCharter {
                Some(charter.clone())
            } else {
                None
            },
        };
        let unanimous = Tally {
            eligible: 100,
            approve: 100,
            reject: 0,
        };
        let ratified = ratify(&charter, &proposal, unanimous, now_after_notice);

        match power.authority() {
            Authority::Community => {
                prop_assert!(filed.is_ok());
                if let Ok(appeal) = filed {
                    prop_assert_eq!(appeal.decision(), decision);
                    prop_assert_eq!(appeal.filed_at_ms(), decided_at_ms);
                    prop_assert_eq!(appeal.status(), AppealStatus::Open { level: 1 });
                }
                prop_assert!(matches!(ratified, Ok(Outcome::Effective { .. })), "expected Effective");
            }
            Authority::HostOperator => {
                prop_assert_eq!(filed, Err(AppealError::HostDecision));
                prop_assert_eq!(ratified, Ok(Outcome::HostOnly));
            }
            Authority::WorldAdmin => {
                prop_assert_eq!(filed, Err(AppealError::AdminDecision));
                prop_assert_eq!(ratified, Ok(Outcome::AwaitsAdmin));
            }
            Authority::Invariant => {
                prop_assert_eq!(filed, Err(AppealError::InvariantDecision));
                prop_assert_eq!(ratified, Ok(Outcome::Forbidden));
            }
        }
    }

    #[test]
    fn prop_appeal_window_and_escalation_levels_match_charter(
        charter in valid_charter_strategy(),
        decided_at_ms in 10u64..=10_000_000_000,
        offset_past_window in 1u64..=10_000,
        reverse_at_step in 0u8..=MAX_APPEAL_LEVELS,
    ) {
        let decision = AppealedDecision {
            power: Power::Appeals,
            decided_at_ms,
        };
        // Before decision and past deadline must both be rejected.
        prop_assert_eq!(
            Appeal::file(&charter, decision, decided_at_ms - 1),
            Err(AppealError::OutsideWindow)
        );
        let deadline = decided_at_ms.saturating_add(charter.appeal_window_ms);
        if let Some(late) = deadline.checked_add(offset_past_window) {
            prop_assert_eq!(
                Appeal::file(&charter, decision, late),
                Err(AppealError::OutsideWindow)
            );
        }

        // Filing at exact deadline succeeds and escalates through charter.appeal_levels.
        let Ok(mut appeal_uphold) = Appeal::file(&charter, decision, deadline) else {
            prop_assert!(false, "filing at exact deadline must succeed");
            return Ok(());
        };
        for step in 1..=charter.appeal_levels {
            let next = appeal_uphold.decide(&charter, false);
            if step < charter.appeal_levels {
                prop_assert_eq!(next, Ok(AppealStatus::Open { level: step + 1 }));
            } else {
                prop_assert_eq!(next, Ok(AppealStatus::Upheld));
            }
        }
        prop_assert_eq!(
            appeal_uphold.decide(&charter, false),
            Err(AppealError::AlreadyClosed)
        );
        prop_assert_eq!(
            appeal_uphold.decide(&charter, true),
            Err(AppealError::AlreadyClosed)
        );

        // Reversing at a valid open level closes immediately as Reversed.
        let Ok(mut appeal_rev) = Appeal::file(&charter, decision, decided_at_ms) else {
            prop_assert!(false, "filing at decided_at_ms must succeed");
            return Ok(());
        };
        let rev_level = (reverse_at_step % charter.appeal_levels) + 1;
        for _ in 1..rev_level {
            let escalated = appeal_rev.decide(&charter, false);
            prop_assert!(matches!(escalated, Ok(AppealStatus::Open { .. })), "expected Open");
        }
        prop_assert_eq!(appeal_rev.decide(&charter, true), Ok(AppealStatus::Reversed));
        prop_assert_eq!(
            appeal_rev.decide(&charter, false),
            Err(AppealError::AlreadyClosed)
        );
    }

    #[test]
    fn prop_pre_approval_queue_honors_charter_reviewers_and_idempotence(
        charter in valid_charter_strategy(),
        sub_id in any::<u64>(),
        reject_other_id in any::<u64>(),
    ) {
        let mut queue = PreApprovalQueue::new();
        let submitted = queue.submit(&charter, sub_id);
        prop_assert_eq!(
            queue.submit(&charter, sub_id),
            Err(QueueError::DuplicateSubmission)
        );

        if !charter.pre_approval {
            prop_assert_eq!(submitted, Ok(QueueState::PublishedDirectly));
            prop_assert!(queue.is_published(sub_id));
            prop_assert_eq!(
                queue.approve(&charter, sub_id, "rev-0"),
                Err(QueueError::NotQueued)
            );
        } else {
            let required = charter.pre_approval_reviewers;
            prop_assert_eq!(
                submitted,
                Ok(QueueState::Queued {
                    approvals: 0,
                    required,
                })
            );
            prop_assert!(!queue.is_published(sub_id));
            prop_assert_eq!(
                queue.approve(&charter, sub_id, ""),
                Err(QueueError::EmptyReviewer)
            );

            for idx in 1..=required {
                let reviewer = format!("reviewer-{idx}");
                let state = queue.approve(&charter, sub_id, &reviewer);
                if idx < required {
                    prop_assert_eq!(
                        state,
                        Ok(QueueState::Queued {
                            approvals: idx,
                            required,
                        })
                    );
                    // Duplicate approval by the same reviewer must be idempotent.
                    let dup = queue.approve(&charter, sub_id, &reviewer);
                    prop_assert_eq!(
                        dup,
                        Ok(QueueState::Queued {
                            approvals: idx,
                            required,
                        })
                    );
                    prop_assert!(!queue.is_published(sub_id));
                } else {
                    prop_assert_eq!(state, Ok(QueueState::Published));
                    prop_assert!(queue.is_published(sub_id));
                }
            }

            // Terminal rejection on a distinct queued submission.
            if reject_other_id != sub_id {
                prop_assert!(queue.submit(&charter, reject_other_id).is_ok());
                prop_assert_eq!(
                    queue.reject(reject_other_id, ""),
                    Err(QueueError::EmptyReviewer)
                );
                prop_assert_eq!(
                    queue.reject(reject_other_id, "rev-final"),
                    Ok(QueueState::Rejected)
                );
                prop_assert!(!queue.is_published(reject_other_id));
                prop_assert_eq!(
                    queue.approve(&charter, reject_other_id, "rev-late"),
                    Err(QueueError::NotQueued)
                );
            }
        }
    }

    #[test]
    fn prop_ratify_threshold_monotonicity_and_amendment_delay(
        current in valid_charter_strategy(),
        next_charter in valid_charter_strategy(),
        opened_at_ms in 0u64..=10_000_000_000,
        eligible in 1u64..=10_000,
        approve in 0u64..=10_000,
        reject in 0u64..=10_000,
    ) {
        let approve = approve.min(eligible);
        let reject = reject.min(eligible - approve);
        let base_tally = Tally {
            eligible,
            approve,
            reject,
        };
        let extra_approve = Tally {
            eligible,
            approve: approve.saturating_add(1).min(eligible),
            reject: reject.min(eligible.saturating_sub(approve.saturating_add(1).min(eligible))),
        };
        // Adding an approve vote without reducing total cast never flips a passing tally to failing.
        if current.ordinary.met_by(base_tally) {
            prop_assert!(current.ordinary.met_by(extra_approve));
        }

        let proposal = Proposal {
            power: Power::AmendCharter,
            opened_at_ms,
            amended: Some(next_charter),
        };
        let until_ms = opened_at_ms.saturating_add(current.notice_ms);
        if until_ms > 0 {
            prop_assert_eq!(
                ratify(&current, &proposal, base_tally, until_ms - 1),
                Ok(Outcome::NoticePending { until_ms })
            );
        }
        let passing = Tally {
            eligible: 100,
            approve: 100,
            reject: 0,
        };
        // Amendment delay must come from `current`, never `next_charter`.
        prop_assert_eq!(
            ratify(&current, &proposal, passing, until_ms),
            Ok(Outcome::Effective {
                effective_at_ms: until_ms.saturating_add(current.amendment_delay_ms),
            })
        );
    }
}
