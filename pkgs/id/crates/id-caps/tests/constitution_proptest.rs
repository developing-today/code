#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_caps::constitution` (`#21495`).

use id_caps::constitution::{
    Authority, Charter, ConstitutionError, MAX_APPEAL_LEVELS, MAX_PERIOD_MS,
    MAX_PRE_APPROVAL_REVIEWERS, Outcome, Power, Proposal, Tally, Threshold, ratify,
};
use proptest::prelude::*;

fn arb_power() -> impl Strategy<Value = Power> {
    proptest::sample::select(Power::ALL.to_vec())
}

fn arb_valid_threshold() -> impl Strategy<Value = Threshold> {
    (1u8..=100u8, 51u8..=100u8).prop_map(|(quorum_percent, approve_percent)| Threshold {
        quorum_percent,
        approve_percent,
    })
}

fn arb_valid_charter() -> impl Strategy<Value = Charter> {
    (
        arb_valid_threshold(),
        arb_valid_threshold(),
        arb_valid_threshold(),
        0u64..=MAX_PERIOD_MS,
        0u64..=MAX_PERIOD_MS,
        1u8..=MAX_APPEAL_LEVELS,
        0u64..=MAX_PERIOD_MS,
        0u64..=MAX_PERIOD_MS,
        any::<bool>(),
        1u8..=MAX_PRE_APPROVAL_REVIEWERS,
    )
        .prop_map(
            |(
                ordinary,
                raw_amend,
                recall,
                notice_ms,
                amendment_delay_ms,
                appeal_levels,
                appeal_window_ms,
                moderator_term_ms,
                pre_approval,
                pre_approval_reviewers,
            )| {
                let amendment = Threshold {
                    quorum_percent: raw_amend.quorum_percent.max(ordinary.quorum_percent),
                    approve_percent: raw_amend.approve_percent.max(ordinary.approve_percent),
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
                    pre_approval_reviewers,
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// `Threshold::met_by` never overflows even at `u64::MAX`, always rejects
    /// `eligible == 0` or `approve + reject > eligible`, and is monotone in
    /// threshold strictness.
    #[test]
    fn threshold_met_by_overflow_free_and_monotone(
        q1 in 1u8..=100u8,
        a1 in 51u8..=100u8,
        dq in 0u8..=100u8,
        da in 0u8..=100u8,
        eligible in any::<u64>(),
        approve in any::<u64>(),
        reject in any::<u64>(),
    ) {
        let t1 = Threshold {
            quorum_percent: q1,
            approve_percent: a1,
        };
        let t2 = Threshold {
            quorum_percent: q1.saturating_add(dq).min(100),
            approve_percent: a1.saturating_add(da).min(100),
        };
        let tally = Tally {
            eligible,
            approve,
            reject,
        };

        let met1 = t1.met_by(tally);
        let met2 = t2.met_by(tally);

        if eligible == 0 || u128::from(approve) + u128::from(reject) > u128::from(eligible) {
            prop_assert!(!met1);
            prop_assert!(!met2);
        }
        // Stricter threshold passing implies weaker threshold also passes.
        if met2 {
            prop_assert!(met1);
        }
    }

    /// Valid charters pass `validate()`, round-trip through JSON, and reject
    /// unknown fields.
    #[test]
    fn valid_charter_validates_and_json_roundtrips(charter in arb_valid_charter()) {
        prop_assert_eq!(charter.validate(), Ok(()));
        let encoded = serde_json::to_string(&charter).expect("serialize");
        let decoded: Charter = serde_json::from_str(&encoded).expect("deserialize");
        prop_assert_eq!(decoded, charter);

        let mut obj: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        if let Some(map) = obj.as_object_mut() {
            map.insert("extra".to_owned(), serde_json::Value::Bool(true));
        }
        prop_assert!(serde_json::from_value::<Charter>(obj).is_err());
    }

    /// Out-of-range charter fields fail closed with the specific expected error.
    #[test]
    fn charter_rejects_out_of_range_parameters(
        over_period in (MAX_PERIOD_MS + 1)..=u64::MAX,
        bad_appeals in (MAX_APPEAL_LEVELS + 1)..=u8::MAX,
        bad_reviewers in (MAX_PRE_APPROVAL_REVIEWERS + 1)..=u8::MAX,
    ) {
        let mut c = Charter::default();
        c.notice_ms = over_period;
        prop_assert_eq!(
            c.validate(),
            Err(ConstitutionError::PeriodTooLong { field: "notice_ms" })
        );

        let mut c = Charter::default();
        c.appeal_levels = bad_appeals;
        prop_assert_eq!(c.validate(), Err(ConstitutionError::BadAppealLevels));

        let mut c = Charter::default();
        c.pre_approval_reviewers = bad_reviewers;
        prop_assert_eq!(c.validate(), Err(ConstitutionError::BadReviewerCount));

        let mut c = Charter::default();
        c.ordinary = Threshold {
            quorum_percent: 60,
            approve_percent: 70,
        };
        c.amendment = Threshold {
            quorum_percent: 50,
            approve_percent: 70,
        };
        prop_assert_eq!(c.validate(), Err(ConstitutionError::WeakAmendment));
    }

    /// `ratify` enforces the full authority split, notice window, threshold,
    /// amendment-mismatch guard, and in-force amendment delay across all 18
    /// powers and arbitrary `u64` timestamps.
    #[test]
    fn ratify_state_machine_invariants(
        charter in arb_valid_charter(),
        next_charter in arb_valid_charter(),
        power in arb_power(),
        opened_at_ms in any::<u64>(),
        now_ms in any::<u64>(),
        eligible in 1u64..=10_000u64,
        approve_pct in 0u64..=100u64,
    ) {
        let approve = eligible * approve_pct / 100;
        let reject = eligible - approve;
        let tally = Tally {
            eligible,
            approve,
            reject,
        };
        let is_amend = power == Power::AmendCharter;
        let proposal = Proposal {
            power,
            opened_at_ms,
            amended: is_amend.then(|| next_charter.clone()),
        };

        // Mismatched `amended` field always returns AmendmentMismatch.
        let bad_proposal = Proposal {
            power,
            opened_at_ms,
            amended: if is_amend { None } else { Some(next_charter) },
        };
        prop_assert_eq!(
            ratify(&charter, &bad_proposal, tally, now_ms),
            Err(ConstitutionError::AmendmentMismatch)
        );

        let outcome = ratify(&charter, &proposal, tally, now_ms).expect("valid inputs");
        match power.authority() {
            Authority::Invariant => prop_assert_eq!(outcome, Outcome::Forbidden),
            Authority::HostOperator => prop_assert_eq!(outcome, Outcome::HostOnly),
            Authority::WorldAdmin | Authority::Community => {
                let until_ms = opened_at_ms.saturating_add(charter.notice_ms);
                if now_ms < until_ms {
                    prop_assert_eq!(outcome, Outcome::NoticePending { until_ms });
                } else if !charter.threshold_for(power).met_by(tally) {
                    prop_assert_eq!(outcome, Outcome::NotPassed);
                } else if power.authority() == Authority::WorldAdmin {
                    prop_assert_eq!(outcome, Outcome::AwaitsAdmin);
                } else if is_amend {
                    prop_assert_eq!(
                        outcome,
                        Outcome::Effective {
                            effective_at_ms: now_ms.saturating_add(charter.amendment_delay_ms),
                        }
                    );
                } else {
                    prop_assert_eq!(
                        outcome,
                        Outcome::Effective {
                            effective_at_ms: now_ms,
                        }
                    );
                }
            }
        }
    }
}

#[test]
fn power_authority_partition_and_serde_roundtrip() {
    let mut admin = 0usize;
    let mut host = 0usize;
    let mut community = 0usize;
    let mut invariant = 0usize;
    for power in Power::ALL {
        match power.authority() {
            Authority::WorldAdmin => admin += 1,
            Authority::HostOperator => host += 1,
            Authority::Community => community += 1,
            Authority::Invariant => invariant += 1,
        }
        let s = serde_json::to_string(&power).unwrap();
        let back: Power = serde_json::from_str(&s).unwrap();
        assert_eq!(back, power);
    }
    assert_eq!((admin, host, community, invariant), (5, 3, 7, 3));
}
