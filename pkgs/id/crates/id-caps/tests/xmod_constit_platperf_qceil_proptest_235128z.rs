//! Cross-module property-based tests for `constitution`,
//! `platform_performance`, and `query_ceiling` (audit batch
//! `2026-12-24T23:51:28Z`).
//!
//! Covers:
//! - Authority partition, notice-period gating, invariant/host refusal, and
//!   amendment delay preservation in `constitution`
//! - Canonical bytes determinism, Ed25519 sign/verify round-trip, and budget
//!   assessment monotonicity in `platform_performance`
//! - Monotonic TTL/ceiling attenuation, expiry boundary, and incomparable
//!   frontier refusal in `query_ceiling`

use ed25519_dalek::SigningKey;
use id_caps::constitution::{
    Authority, Charter, ConstitutionError, MAX_APPEAL_LEVELS, MAX_PERIOD_MS,
    MAX_PRE_APPROVAL_REVIEWERS, Outcome, Power, Proposal, Tally, ratify,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::{
    PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceEvidenceStatus, PlatformPerformanceEvidence,
    SignedPlatformPerformanceEvidence, assess_update_budget, classify_performance_evidence,
};
use id_caps::query_ceiling::{CeilingAttenuateError, CeilingQueryCap};
use id_core::freshness::{Frontier, InputFrontier, InputId};
use id_core::signed_envelope::LogicalGraphId;
use id_core::graph::query::{Query, TermPattern, TriplePattern, Variable};
use proptest::prelude::*;

fn arb_power() -> impl Strategy<Value = Power> {
    prop::sample::select(Power::ALL.to_vec())
}

fn frontier_at(input: &str, head_seq: u64) -> Frontier {
    Frontier::from_inputs([(InputId::new(input), InputFrontier::list(head_seq, 0))])
}

fn sample_query(graph_byte: u8) -> Query {
    let var = Variable::new("s").ok();
    let patterns = match var.clone() {
        Some(v) => vec![TriplePattern {
            graph: Some(LogicalGraphId::new([graph_byte; 32])),
            subject: Some(TermPattern::Var(v)),
            predicate: None,
            object: None,
        }],
        None => Vec::new(),
    };
    Query {
        patterns,
        projection: var.into_iter().collect(),
        limit: None,
        cursor: None,
    }
}

proptest! {
    #[test]
    fn constitution_ratify_respects_authority_notice_and_charter_bounds(
        power in arb_power(),
        opened_at in 0u64..1_000_000_000u64,
        elapsed in 0u64..1_000_000_000u64,
        eligible in 1u64..1000u64,
        approve_pct in 0u64..=100u64,
    ) {
        let charter = Charter::default();
        prop_assert_eq!(charter.validate(), Ok(()));

        let approve = eligible * approve_pct / 100;
        let reject = eligible - approve;
        let tally = Tally {
            eligible,
            approve,
            reject,
        };
        let amended = if power == Power::AmendCharter {
            Some(charter.clone())
        } else {
            None
        };
        let proposal = Proposal {
            power,
            opened_at_ms: opened_at,
            amended,
        };
        let now_ms = opened_at.saturating_add(elapsed);
        let res = ratify(&charter, &proposal, tally, now_ms);
        prop_assert!(res.is_ok());

        if let Ok(outcome) = res {
            match power.authority() {
                Authority::Invariant => prop_assert_eq!(outcome, Outcome::Forbidden),
                Authority::HostOperator => prop_assert_eq!(outcome, Outcome::HostOnly),
                Authority::WorldAdmin | Authority::Community => {
                    let until = opened_at.saturating_add(charter.notice_ms);
                    if now_ms < until {
                        prop_assert_eq!(outcome, Outcome::NoticePending { until_ms: until });
                    } else if !charter.threshold_for(power).met_by(tally) {
                        prop_assert_eq!(outcome, Outcome::NotPassed);
                    } else if power.authority() == Authority::WorldAdmin {
                        prop_assert_eq!(outcome, Outcome::AwaitsAdmin);
                    } else if power == Power::AmendCharter {
                        prop_assert_eq!(
                            outcome,
                            Outcome::Effective {
                                effective_at_ms: now_ms.saturating_add(charter.amendment_delay_ms),
                            }
                        );
                    } else {
                        prop_assert_eq!(outcome, Outcome::Effective { effective_at_ms: now_ms });
                    }
                }
            }
        }

        // Out-of-range charter fields fail closed.
        let mut bad_levels = charter.clone();
        bad_levels.appeal_levels = MAX_APPEAL_LEVELS + 1;
        prop_assert!(bad_levels.validate().is_err());

        let mut bad_reviewers = charter.clone();
        bad_reviewers.pre_approval_reviewers = MAX_PRE_APPROVAL_REVIEWERS + 1;
        prop_assert!(bad_reviewers.validate().is_err());

        let mut bad_period = charter;
        bad_period.notice_ms = MAX_PERIOD_MS + 1;
        prop_assert!(bad_period.validate().is_err());

        // Mismatched AmendCharter vs amended field returns AmendmentMismatch.
        let mismatch = Proposal {
            power: Power::AmendCharter,
            opened_at_ms: 0,
            amended: None,
        };
        prop_assert_eq!(
            ratify(&Charter::default(), &mismatch, tally, 0),
            Err(ConstitutionError::AmendmentMismatch)
        );
    }

    #[test]
    fn platform_performance_signing_and_budget_assessment_are_monotonic(
        key_byte in 1u8..250u8,
        observed_ups in 1u64..200_000u64,
        required_ups in 1u64..200_000u64,
    ) {
        let key = SigningKey::from_bytes(&[key_byte; 32]);
        let decl = SignedPlatformDeclaration::sign(
            gemini_platform_declaration(
                ProviderIdentity::from_verifying_key(&key.verifying_key()),
                1,
                1_700_000_000,
            ),
            &key,
        );
        let ev = PlatformPerformanceEvidence {
            format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
            base_declaration_digest: decl.declaration.digest(),
            guest: "roc-world-example".to_owned(),
            guest_version: "sha256:guest-v1".to_owned(),
            runtime: "roc-wasm".to_owned(),
            runtime_version: "1.0.0".to_owned(),
            fixture: "ecs-entity-query".to_owned(),
            fixture_version: "1".to_owned(),
            fixture_digest: "b".repeat(64),
            entity_count: 10_000,
            update_count: 100_000,
            query_profile: vec!["position.iter".to_owned(), "velocity.get".to_owned()],
            component_access: vec!["position:read".to_owned(), "velocity:read".to_owned()],
            host_profile: "runner-x86_64".to_owned(),
            cpu_model: "Audit CPU".to_owned(),
            cpu_cores: 8,
            memory_bytes: 16 * 1024 * 1024 * 1024,
            os_release: "linux-6.1".to_owned(),
            minimum_updates_per_second: observed_ups,
            sample_count: 5,
            measurement_window_ms: 1_000,
        };

        // Canonical bytes and digest are deterministic.
        prop_assert_eq!(ev.canonical_bytes(), ev.canonical_bytes());
        prop_assert_eq!(ev.digest().len(), 64);

        let signed = SignedPlatformPerformanceEvidence::sign(ev, &key);
        let status = classify_performance_evidence(&decl, Some(&signed));
        prop_assert!(matches!(status, Ok(PerformanceEvidenceStatus::Verified(_))), "expected Ok(PerformanceEvidenceStatus::Verified)");

        // Absent evidence classifies as Unknown.
        prop_assert_eq!(
            classify_performance_evidence(&decl, None),
            Ok(PerformanceEvidenceStatus::Unknown)
        );

        // Update budget is met iff observed_ups >= required_ups.
        let budget = assess_update_budget(&decl, Some(&signed), "runner-x86_64", required_ups);
        prop_assert_eq!(
            matches!(budget, id_caps::platform_performance::PerformanceBudgetStatus::MeetsBudget { .. }),
            observed_ups >= required_ups
        );
    }

    #[test]
    fn query_ceiling_attenuation_and_expiry_are_monotonic(
        graph_byte in any::<u8>(),
        base_seq in 0u64..10_000u64,
        req_seq in 0u64..10_000u64,
        base_exp in 1u64..10_000u64,
        req_exp in 0u64..10_000u64,
        now in 0u64..10_000u64,
    ) {
        let query = sample_query(graph_byte);
        let cap = CeilingQueryCap::issue(
            LogicalGraphId::new([graph_byte; 32]),
            &query,
            frontier_at("feed", base_seq),
            base_exp,
        );

        prop_assert!(cap.matches_query(&query));
        prop_assert_eq!(cap.is_expired(now), now >= base_exp);
        prop_assert_eq!(cap.remaining_ttl_secs(now), base_exp.saturating_sub(now));
        prop_assert_eq!(cap.admits(&frontier_at("feed", req_seq)), req_seq <= base_seq);

        let att = cap.attenuate(req_exp, frontier_at("feed", req_seq));
        if req_exp > base_exp {
            prop_assert_eq!(
                att,
                Err(CeilingAttenuateError::LaterExpiry {
                    cap_expires_at: base_exp,
                    requested: req_exp,
                })
            );
        } else if req_seq > base_seq {
            prop_assert_eq!(att, Err(CeilingAttenuateError::RaisedCeiling));
        } else {
            prop_assert!(att.is_ok());
            if let Ok(child) = att {
                prop_assert_eq!(child.graph, cap.graph);
                prop_assert_eq!(child.query_digest, cap.query_digest);
                prop_assert_eq!(child.expires_at, req_exp);
                prop_assert!(child.admits(&frontier_at("feed", req_seq)));
            }
        }

        // Disjoint input frontier is incomparable and must fail closed.
        let incomp = cap.attenuate(base_exp, frontier_at("other-feed", base_seq));
        prop_assert_eq!(incomp, Err(CeilingAttenuateError::IncomparableCeiling));
    }
}
