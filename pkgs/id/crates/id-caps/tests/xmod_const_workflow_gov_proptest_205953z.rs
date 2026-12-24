//! Cross-module property-based tests for the `constitution` x `constitution_workflow` x `governance` seam.
//!
//! Run telemetry:
//! - Model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): `2026-12-23T20:59:53Z`
//! - Timestamp (`America/Chicago`): `2026-12-23T14:59:53-06:00`
//! - Seed: `Gemini|2026-12-23T20:59:53Z|2026-12-23T14:59:53-06:00`

use id_caps::constitution::{
    Charter, MAX_APPEAL_LEVELS, MAX_PERIOD_MS, MAX_PRE_APPROVAL_REVIEWERS, Power, Tally, Threshold,
};
use id_caps::constitution_workflow::{PreApprovalQueue, QueueState};
use id_caps::governance::GovernanceScopes;
use proptest::prelude::*;

fn valid_charter(
    ord_q: u8,
    ord_a: u8,
    amd_q: u8,
    amd_a: u8,
    reviewers: u8,
) -> Charter {
    Charter {
        ordinary: Threshold {
            quorum_percent: ord_q,
            approve_percent: ord_a,
        },
        amendment: Threshold {
            quorum_percent: amd_q.max(ord_q),
            approve_percent: amd_a.max(ord_a),
        },
        notice_ms: 1_000,
        amendment_delay_ms: 1_000,
        appeal_levels: 1,
        appeal_window_ms: 1_000,
        moderator_term_ms: 0,
        recall: Threshold {
            quorum_percent: ord_q,
            approve_percent: ord_a,
        },
        pre_approval: true,
        pre_approval_reviewers: reviewers,
    }
}

proptest! {
    #[test]
    fn prop_charter_validation_and_threshold_monotonicity(
        ord_q in 1_u8..=100_u8,
        ord_a in 51_u8..=100_u8,
        amd_q in 1_u8..=100_u8,
        amd_a in 51_u8..=100_u8,
        eligible in 1_u64..=1_000_u64,
        approve in 0_u64..=1_000_u64,
        reject in 0_u64..=1_000_u64,
    ) {
        let charter = valid_charter(ord_q, ord_a, amd_q, amd_a, 1);
        prop_assert!(charter.validate().is_ok());
        prop_assert!(charter.notice_ms <= MAX_PERIOD_MS);
        prop_assert!(charter.appeal_levels <= MAX_APPEAL_LEVELS);

        let approve_clamped = approve.min(eligible);
        let reject_clamped = reject.min(eligible.saturating_sub(approve_clamped));
        let t1 = Tally {
            eligible,
            approve: approve_clamped,
            reject: reject_clamped,
        };
        let t2 = Tally {
            eligible,
            approve: approve_clamped.saturating_add(1).min(eligible),
            reject: reject_clamped.saturating_sub(1),
        };
        if charter.ordinary.met_by(t1) {
            prop_assert!(charter.ordinary.met_by(t2));
        }
    }

    #[test]
    fn prop_pre_approval_queue_publishes_after_distinct_reviewers(
        reviewers in 1_u8..=MAX_PRE_APPROVAL_REVIEWERS.min(6),
        submission_id in 1_u64..=10_000_u64,
    ) {
        let charter = valid_charter(10, 51, 20, 60, reviewers);
        prop_assert!(charter.validate().is_ok());

        let mut queue = PreApprovalQueue::new();
        let submitted = queue.submit(&charter, submission_id);
        prop_assert_eq!(submitted, Ok(QueueState::Queued { approvals: 0, required: reviewers }));
        prop_assert!(!queue.is_published(submission_id));

        // Empty reviewer is always rejected
        prop_assert!(queue.approve(&charter, submission_id, "").is_err());

        for idx in 0..reviewers {
            let reviewer = format!("rev-{idx}");
            let Ok(state) = queue.approve(&charter, submission_id, &reviewer) else {
                prop_assert!(false, "distinct reviewer approval should succeed");
                return Ok(());
            };
            if idx + 1 < reviewers {
                prop_assert_eq!(state, QueueState::Queued { approvals: idx + 1, required: reviewers });
                prop_assert!(!queue.is_published(submission_id));
            } else {
                prop_assert_eq!(state, QueueState::Published);
                prop_assert!(queue.is_published(submission_id));
            }
        }
    }

    #[test]
    fn prop_governance_scopes_lattice_and_attenuation_invariants(
        raw_a in 0_u16..=GovernanceScopes::all_recognized().bits(),
        raw_b in 0_u16..=GovernanceScopes::all_recognized().bits(),
    ) {
        let mask = GovernanceScopes::all_recognized().bits();
        let Some(a) = GovernanceScopes::from_bits(raw_a & mask) else {
            prop_assert!(false, "masked bits should construct valid GovernanceScopes");
            return Ok(());
        };
        let Some(b) = GovernanceScopes::from_bits(raw_b & mask) else {
            prop_assert!(false, "masked bits should construct valid GovernanceScopes");
            return Ok(());
        };

        prop_assert_eq!(GovernanceScopes::from_bits(a.bits()), Some(a));
        let u = a.union(b);
        let inter = a.intersect(b);
        prop_assert!(u.contains(a));
        prop_assert!(u.contains(b));
        prop_assert!(a.contains(inter));
        prop_assert!(b.contains(inter));

        let expected_ok = a.contains(GovernanceScopes::DELEGATE) && a.implied().contains(b);
        prop_assert_eq!(a.attenuate(b).is_some(), expected_ok);
    }

    #[test]
    fn prop_constitution_power_authority_and_threshold_consistency(
        power_idx in 0..Power::ALL.len(),
    ) {
        let power = Power::ALL[power_idx];
        let charter = valid_charter(10, 51, 25, 67, 2);
        let threshold = charter.threshold_for(power);
        prop_assert!(threshold.quorum_percent >= 1 && threshold.quorum_percent <= 100);
        prop_assert!(threshold.approve_percent >= 51 && threshold.approve_percent <= 100);
        let _authority = power.authority();
    }
}
