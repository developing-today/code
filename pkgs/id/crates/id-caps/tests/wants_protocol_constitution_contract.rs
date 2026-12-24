//! Contract and property tests pinning `id_caps::constitution` against
//! `WANTS_PROTOCOL.md` (18-power authority split across `WorldAdmin`,
//! `HostOperator`, `Community`, and `Invariant`, `Charter` range bounds
//! and `serde(deny_unknown_fields)`, `Threshold::met_by` overflow-free
//! arithmetic, `ratify` precedence and amendment-delay semantics, and
//! `ConstitutionError` `Display` formatting).

use std::collections::BTreeSet;

use id_caps::constitution::{
    Authority, Charter, ConstitutionError, MAX_APPEAL_LEVELS, MAX_PERIOD_MS,
    MAX_PRE_APPROVAL_REVIEWERS, Outcome, Power, Proposal, Tally, Threshold, ratify,
};
use proptest::prelude::*;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

#[test]
fn power_catalog_authority_partition_and_constants_match_design() {
    assert_eq!(Power::ALL.len(), 18);
    assert_eq!(MAX_PERIOD_MS, 366 * DAY_MS);
    assert_eq!(MAX_APPEAL_LEVELS, 5);
    assert_eq!(MAX_PRE_APPROVAL_REVIEWERS, 16);

    let unique: BTreeSet<Power> = Power::ALL.iter().copied().collect();
    assert_eq!(unique.len(), 18);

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
    }
    assert_eq!(admin, 5);
    assert_eq!(host, 3);
    assert_eq!(community, 7);
    assert_eq!(invariant, 3);
}

#[test]
fn charter_validation_covers_every_boundary_and_error_display() {
    let default_charter = Charter::default();
    assert_eq!(default_charter.validate(), Ok(()));
    assert!(!default_charter.pre_approval);

    // Every error variant formats non-empty Display text.
    let samples = [
        ConstitutionError::BadThreshold { field: "ordinary" },
        ConstitutionError::WeakAmendment,
        ConstitutionError::PeriodTooLong { field: "notice_ms" },
        ConstitutionError::BadAppealLevels,
        ConstitutionError::BadReviewerCount,
        ConstitutionError::AmendmentMismatch,
    ];
    for err in samples {
        assert!(!format!("{err}").is_empty());
    }

    // Period upper bounds: MAX_PERIOD_MS passes, MAX_PERIOD_MS + 1 fails.
    let mut max_periods = default_charter.clone();
    max_periods.notice_ms = MAX_PERIOD_MS;
    max_periods.amendment_delay_ms = MAX_PERIOD_MS;
    max_periods.appeal_window_ms = MAX_PERIOD_MS;
    max_periods.moderator_term_ms = MAX_PERIOD_MS;
    assert_eq!(max_periods.validate(), Ok(()));

    let period_mutators: [(&'static str, fn(&mut Charter)); 4] = [
        ("notice_ms", |c| c.notice_ms = MAX_PERIOD_MS + 1),
        ("amendment_delay_ms", |c| {
            c.amendment_delay_ms = MAX_PERIOD_MS + 1;
        }),
        ("appeal_window_ms", |c| {
            c.appeal_window_ms = MAX_PERIOD_MS + 1;
        }),
        ("moderator_term_ms", |c| {
            c.moderator_term_ms = MAX_PERIOD_MS + 1;
        }),
    ];
    for (field, mutator) in period_mutators {
        let mut c = default_charter.clone();
        mutator(&mut c);
        assert_eq!(
            c.validate(),
            Err(ConstitutionError::PeriodTooLong { field })
        );
    }

    // Appeal levels and pre-approval reviewers bounds.
    let mut c = default_charter.clone();
    c.appeal_levels = MAX_APPEAL_LEVELS;
    c.pre_approval_reviewers = MAX_PRE_APPROVAL_REVIEWERS;
    assert_eq!(c.validate(), Ok(()));

    c.appeal_levels = MAX_APPEAL_LEVELS + 1;
    assert_eq!(c.validate(), Err(ConstitutionError::BadAppealLevels));

    let mut c2 = default_charter;
    c2.pre_approval_reviewers = 0;
    assert_eq!(c2.validate(), Err(ConstitutionError::BadReviewerCount));
}

#[test]
fn serde_snake_case_and_deny_unknown_fields_contract() {
    let charter = Charter::default();
    let encoded = serde_json::to_string(&charter);
    assert!(encoded.is_ok());
    if let Ok(json_str) = encoded {
        let decoded: Result<Charter, _> = serde_json::from_str(&json_str);
        assert_eq!(decoded.ok(), Some(charter));

        let with_unknown = json_str.replacen('{', r#"{"extra_flag":1,"#, 1);
        assert!(serde_json::from_str::<Charter>(&with_unknown).is_err());
    }

    let bad_threshold = r#"{"quorum_percent":25,"approve_percent":51,"extra":true}"#;
    assert!(serde_json::from_str::<Threshold>(bad_threshold).is_err());

    let bad_tally = r#"{"eligible":10,"approve":6,"reject":4,"abstain":0}"#;
    assert!(serde_json::from_str::<Tally>(bad_tally).is_err());

    let bad_proposal = r#"{"power":"content_rules","opened_at_ms":0,"amended":null,"x":1}"#;
    assert!(serde_json::from_str::<Proposal>(bad_proposal).is_err());

    for (authority, wire) in [
        (Authority::WorldAdmin, "\"world_admin\""),
        (Authority::HostOperator, "\"host_operator\""),
        (Authority::Community, "\"community\""),
        (Authority::Invariant, "\"invariant\""),
    ] {
        assert_eq!(
            serde_json::to_string(&authority).ok().as_deref(),
            Some(wire)
        );
    }
}

#[test]
fn ratify_enforces_precedence_and_saturating_timestamps() {
    let charter = Charter::default();
    let unanimous = Tally {
        eligible: 100,
        approve: 100,
        reject: 0,
    };

    // Invariant and HostOperator refuse even before notice period elapses.
    let early_invariant = Proposal {
        power: Power::RewriteLog,
        opened_at_ms: 1_000,
        amended: None,
    };
    assert_eq!(
        ratify(&charter, &early_invariant, unanimous, 1_000),
        Ok(Outcome::Forbidden)
    );

    let early_host = Proposal {
        power: Power::RunWorld,
        opened_at_ms: 1_000,
        amended: None,
    };
    assert_eq!(
        ratify(&charter, &early_host, unanimous, 1_000),
        Ok(Outcome::HostOnly)
    );

    // Saturating timestamp arithmetic near u64::MAX never panics or wraps.
    let near_max = Proposal {
        power: Power::AmendCharter,
        opened_at_ms: u64::MAX - 10,
        amended: Some(Charter::default()),
    };
    assert_eq!(
        ratify(&charter, &near_max, unanimous, u64::MAX),
        Ok(Outcome::Effective {
            effective_at_ms: u64::MAX,
        })
    );
}

proptest! {
    #[test]
    fn prop_invariants_and_host_powers_never_become_effective_or_await_admin(
        power in proptest::sample::select(&Power::ALL[..]),
        eligible in 0u64..1_000,
        approve in 0u64..1_000,
        reject in 0u64..1_000,
        now_ms in 0u64..10_000_000_000,
    ) {
        let charter = Charter::default();
        let proposal = Proposal {
            power,
            opened_at_ms: 0,
            amended: if power == Power::AmendCharter {
                Some(Charter::default())
            } else {
                None
            },
        };
        let res = ratify(&charter, &proposal, Tally { eligible, approve, reject }, now_ms);
        prop_assert!(res.is_ok());
        if let Ok(outcome) = res {
            match power.authority() {
                Authority::Invariant => prop_assert_eq!(outcome, Outcome::Forbidden),
                Authority::HostOperator => prop_assert_eq!(outcome, Outcome::HostOnly),
                Authority::WorldAdmin => prop_assert!(matches!(
                    outcome,
                    Outcome::AwaitsAdmin | Outcome::NoticePending { .. } | Outcome::NotPassed
                ), "expected Outcome"),
                Authority::Community => prop_assert!(matches!(
                    outcome,
                    Outcome::Effective { .. } | Outcome::NoticePending { .. } | Outcome::NotPassed
                ), "expected Outcome"),
            }
        }
    }

    #[test]
    fn prop_threshold_met_by_rejects_overcast_and_zero_eligible(
        quorum in 1u8..=100,
        approve_pct in 51u8..=100,
        eligible in 0u64..500,
        extra in 1u64..500,
    ) {
        let t = Threshold {
            quorum_percent: quorum,
            approve_percent: approve_pct,
        };
        prop_assert!(!t.met_by(Tally {
            eligible: 0,
            approve: 0,
            reject: 0,
        }), "condition must hold");
        prop_assert!(!t.met_by(Tally {
            eligible,
            approve: eligible.saturating_add(extra),
            reject: 0,
        }), "condition must hold");
    }

    #[test]
    fn prop_amendment_always_uses_in_force_delay_not_proposed_delay(
        in_force_delay in 0u64..=MAX_PERIOD_MS,
        proposed_delay in 0u64..=MAX_PERIOD_MS,
        now_ms in (4 * DAY_MS)..(10 * DAY_MS),
    ) {
        let in_force = Charter {
            amendment_delay_ms: in_force_delay,
            ..Charter::default()
        };
        let proposed = Charter {
            amendment_delay_ms: proposed_delay,
            ..Charter::default()
        };
        let proposal = Proposal {
            power: Power::AmendCharter,
            opened_at_ms: 0,
            amended: Some(proposed),
        };
        let tally = Tally {
            eligible: 100,
            approve: 80,
            reject: 20,
        };
        let res = ratify(&in_force, &proposal, tally, now_ms);
        prop_assert_eq!(
            res,
            Ok(Outcome::Effective {
                effective_at_ms: now_ms.saturating_add(in_force_delay),
            })
        );
    }
}
