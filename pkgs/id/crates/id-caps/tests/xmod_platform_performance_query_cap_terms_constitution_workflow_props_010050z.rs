//! Cross-module property-based tests for `platform_performance`,
//! `query_cap_terms`, and `constitution_workflow` invariants in `id-caps`.
//!
//! Run 90 (`010050z`) additive producer audit batch.
//! Refs #20785, Refs #4403.

#![forbid(unsafe_code)]

use std::num::{NonZeroU32, NonZeroU64};

use ed25519_dalek::SigningKey;
use id_caps::constitution::{Authority, Charter, Power};
use id_caps::constitution_workflow::{
    Appeal, AppealError, AppealStatus, AppealedDecision, PreApprovalQueue, QueueError, QueueState,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::{
    InsufficientPerformanceSampling, PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceBudgetStatus,
    PerformanceEvidenceRefusal, PerformanceEvidenceStatus, PerformanceLimitDimension,
    PerformanceSamplingFloor, PlatformPerformanceEvidence, SignedPlatformPerformanceEvidence,
    assess_fixture_update_budget, assess_sampled_fixture_update_budget, assess_update_budget,
    classify_performance_evidence,
};
use id_caps::query_cap::{QueryCap, ServeError};
use id_caps::query_cap_terms::{
    Narrowing, QueryCapTerms, ReadContext, ReadMode, TermsAttenuateError, TermsServeError,
    freshness_narrows, serve_terms,
};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::read_freshness::{FreshnessContract, PolicyView};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

fn signing_key_from_seed(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

fn signed_declaration(key: &SigningKey) -> SignedPlatformDeclaration {
    SignedPlatformDeclaration::sign(
        gemini_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            1,
            1_700_000_000,
        ),
        key,
    )
}

fn make_evidence(
    declaration: &SignedPlatformDeclaration,
    host_profile: &str,
    fixture_digest: String,
    minimum_updates_per_second: u64,
    sample_count: u32,
    measurement_window_ms: u64,
) -> PlatformPerformanceEvidence {
    PlatformPerformanceEvidence {
        format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
        base_declaration_digest: declaration.declaration.digest(),
        guest: "roc-world-audit".to_owned(),
        guest_version: "sha256:guest-audit-v1".to_owned(),
        runtime: "roc-wasm".to_owned(),
        runtime_version: "1.0.0".to_owned(),
        fixture: "ecs-entity-query".to_owned(),
        fixture_version: "1".to_owned(),
        fixture_digest,
        entity_count: 10_000,
        update_count: 100_000,
        query_profile: vec!["position.iter".to_owned(), "velocity.get".to_owned()],
        component_access: vec!["position:read".to_owned(), "velocity:read".to_owned()],
        host_profile: host_profile.to_owned(),
        cpu_model: "Audit CPU".to_owned(),
        cpu_cores: 8,
        memory_bytes: 16 * 1024 * 1024 * 1024,
        os_release: "linux-6.1".to_owned(),
        minimum_updates_per_second,
        sample_count,
        measurement_window_ms,
    }
}

fn hex_digest_64(nibble: u8) -> String {
    let ch = match nibble % 16 {
        0 => '0',
        1 => '1',
        2 => '2',
        3 => '3',
        4 => '4',
        5 => '5',
        6 => '6',
        7 => '7',
        8 => '8',
        9 => '9',
        10 => 'a',
        11 => 'b',
        12 => 'c',
        13 => 'd',
        14 => 'e',
        _ => 'f',
    };
    let mut out = String::with_capacity(64);
    for _ in 0..64 {
        out.push(ch);
    }
    out
}

fn test_graph(id_byte: u8) -> LogicalGraphId {
    LogicalGraphId::new([id_byte; 32])
}

fn test_snapshot() -> Snapshot {
    let assertion = StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            [1_u8; 32],
        )),
        index: 0,
        graph: test_graph(7),
        triple: Triple::new(
            Term::typed(1, vec![10]),
            Term::typed(2, vec![20]),
            Term::typed(3, vec![30]),
        ),
        source_record: None,
    };
    Snapshot::new(vec![assertion])
}

fn test_query() -> Result<Query, String> {
    let subject = Variable::new("s").map_err(|err| format!("Variable::new failed: {err}"))?;
    Ok(Query {
        patterns: vec![TriplePattern {
            graph: Some(test_graph(7)),
            subject: Some(TermPattern::Var(subject.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![subject],
        limit: None,
        cursor: None,
    })
}

fn arb_read_mode() -> impl Strategy<Value = ReadMode> {
    prop_oneof![Just(ReadMode::OneShot), Just(ReadMode::Live)]
}

fn arb_freshness_contract() -> impl Strategy<Value = FreshnessContract> {
    prop_oneof![
        Just(FreshnessContract::ServeAndName),
        (1_u64..=600_000_u64).prop_map(|max_age_ms| FreshnessContract::RequireFreshProof {
            max_age_ms,
        }),
    ]
}

proptest! {
    /// Property 1: `PlatformPerformanceEvidence` canonical bytes and digest are
    /// deterministic, valid signatures verify against their declaration, absent
    /// evidence is `Unknown`, and payload or key tampering fails with `BadSignature`.
    #[test]
    fn prop_platform_performance_evidence_canonical_digest_and_sign_verify_invariants(
        seed_byte in 1_u8..=250_u8,
        ups in 1_u64..=1_000_000_u64,
        samples in 1_u32..=128_u32,
        window_ms in 1_u64..=60_000_u64,
        nibble in 0_u8..16_u8,
    ) {
        let key = signing_key_from_seed(seed_byte);
        let wrong_key = signing_key_from_seed(seed_byte.wrapping_add(1));
        let decl = signed_declaration(&key);
        let ev = make_evidence(&decl, "runner-x86_64-a", hex_digest_64(nibble), ups, samples, window_ms);

        let bytes_a = ev.canonical_bytes();
        let bytes_b = ev.canonical_bytes();
        prop_assert_eq!(bytes_a, bytes_b);

        let digest_a = ev.digest();
        let digest_b = ev.digest();
        prop_assert_eq!(&digest_a, &digest_b);
        prop_assert_eq!(digest_a.len(), 64);
        prop_assert!(digest_a.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));

        let unknown = classify_performance_evidence(&decl, None);
        prop_assert_eq!(unknown, Ok(PerformanceEvidenceStatus::Unknown));

        let signed = SignedPlatformPerformanceEvidence::sign(ev.clone(), &key);
        let verified = classify_performance_evidence(&decl, Some(&signed));
        prop_assert!(matches!(verified, Ok(PerformanceEvidenceStatus::Verified(_))));

        let mut tampered = signed.clone();
        tampered.evidence.minimum_updates_per_second = ups.saturating_add(1);
        prop_assert_eq!(
            tampered.verify_for(&decl),
            Err(PerformanceEvidenceRefusal::BadSignature)
        );

        let wrong_signed = SignedPlatformPerformanceEvidence::sign(ev, &wrong_key);
        prop_assert_eq!(
            wrong_signed.verify_for(&decl),
            Err(PerformanceEvidenceRefusal::BadSignature)
        );
    }

    /// Property 2: Update budget assessment is monotone in throughput, fixture
    /// digest mismatches are refused, and sampling floors gate verified results
    /// without masking `Unknown` evidence.
    #[test]
    fn prop_platform_performance_budget_monotonicity_and_sampling_floor(
        observed_ups in 1_u64..=500_000_u64,
        required_ups in 1_u64..=500_000_u64,
        sample_count in 1_u32..=32_u32,
        window_ms in 10_u64..=10_000_u64,
        floor_samples in 1_u32..=32_u32,
        floor_window_ms in 10_u64..=10_000_u64,
        nibble in 0_u8..16_u8,
    ) {
        let key = signing_key_from_seed(42);
        let decl = signed_declaration(&key);
        let digest = hex_digest_64(nibble);
        let other_digest = hex_digest_64(nibble.wrapping_add(1));
        let ev = make_evidence(
            &decl,
            "runner-x86_64-a",
            digest.clone(),
            observed_ups,
            sample_count,
            window_ms,
        );
        let signed = SignedPlatformPerformanceEvidence::sign(ev, &key);

        let status = assess_update_budget(&decl, Some(&signed), "runner-x86_64-a", required_ups);
        if observed_ups >= required_ups {
            prop_assert!(status.meets_budget());
            prop_assert_eq!(
                status,
                PerformanceBudgetStatus::MeetsBudget {
                    required_updates_per_second: required_ups,
                    observed_updates_per_second: observed_ups,
                }
            );
        } else {
            prop_assert!(!status.meets_budget());
            prop_assert_eq!(
                status,
                PerformanceBudgetStatus::BelowBudget {
                    required_updates_per_second: required_ups,
                    observed_updates_per_second: observed_ups,
                    limiting_dimension: PerformanceLimitDimension::UpdateThroughput,
                }
            );
        }

        let mismatch = assess_fixture_update_budget(
            &decl,
            Some(&signed),
            "runner-x86_64-a",
            &other_digest,
            required_ups,
        );
        prop_assert_eq!(
            mismatch,
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::FixtureDigestMismatch {
                expected: other_digest,
                observed: digest.clone(),
            })
        );

        let Some(nz_samples) = NonZeroU32::new(floor_samples) else {
            prop_assert!(false, "floor_samples must be non-zero");
            return Ok(());
        };
        let Some(nz_window) = NonZeroU64::new(floor_window_ms) else {
            prop_assert!(false, "floor_window_ms must be non-zero");
            return Ok(());
        };
        let floor = PerformanceSamplingFloor {
            samples: nz_samples,
            window_ms: nz_window,
        };

        let absent_sampled = assess_sampled_fixture_update_budget(
            &decl,
            None,
            "runner-x86_64-a",
            &digest,
            required_ups,
            floor,
        );
        prop_assert_eq!(absent_sampled, Ok(PerformanceBudgetStatus::Unknown));

        let sampled = assess_sampled_fixture_update_budget(
            &decl,
            Some(&signed),
            "runner-x86_64-a",
            &digest,
            required_ups,
            floor,
        );
        if sample_count < floor_samples || window_ms < floor_window_ms {
            prop_assert_eq!(
                sampled,
                Err(InsufficientPerformanceSampling {
                    observed_samples: sample_count,
                    observed_window_ms: window_ms,
                })
            );
        } else {
            prop_assert!(sampled.is_ok());
        }
    }

    /// Property 3: Host profile mismatches, whitespace-only expected host
    /// profiles, and zero required throughput are always refused cleanly.
    #[test]
    fn prop_platform_performance_host_profile_and_zero_throughput_refusals(
        host_idx_a in 0_u8..8_u8,
        host_idx_b in 0_u8..8_u8,
        required_ups in 1_u64..=100_000_u64,
    ) {
        let key = signing_key_from_seed(17);
        let decl = signed_declaration(&key);
        let host_a = format!("runner-profile-{host_idx_a}");
        let host_b = format!("runner-profile-{host_idx_b}");
        let ev = make_evidence(&decl, &host_a, hex_digest_64(3), required_ups, 5, 1_000);
        let signed = SignedPlatformPerformanceEvidence::sign(ev, &key);

        let blank_host = assess_update_budget(&decl, Some(&signed), "   ", required_ups);
        prop_assert_eq!(
            blank_host,
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidField(
                "expected_host_profile"
            ))
        );

        let zero_req = assess_update_budget(&decl, Some(&signed), &host_a, 0);
        prop_assert_eq!(
            zero_req,
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidRequiredThroughput)
        );

        let cross_host = assess_update_budget(&decl, Some(&signed), &host_b, required_ups);
        if host_a == host_b {
            prop_assert!(cross_host.meets_budget());
        } else {
            prop_assert_eq!(
                cross_host,
                PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::HostProfileMismatch {
                    expected: host_b,
                    observed: host_a,
                })
            );
        }
    }

    /// Property 4: `ReadMode::covers` and `freshness_narrows` form reflexive,
    /// transitive preorders and reject widening from stricter to looser terms.
    #[test]
    fn prop_query_cap_terms_read_mode_and_freshness_narrows_preorder(
        m1 in arb_read_mode(),
        m2 in arb_read_mode(),
        m3 in arb_read_mode(),
        f1 in arb_freshness_contract(),
        f2 in arb_freshness_contract(),
        f3 in arb_freshness_contract(),
        max_age_ms in 1_u64..=600_000_u64,
    ) {
        prop_assert!(m1.covers(m1));
        if m1.covers(m2) && m2.covers(m3) {
            prop_assert!(m1.covers(m3));
        }
        prop_assert!(!ReadMode::OneShot.covers(ReadMode::Live));

        prop_assert!(freshness_narrows(f1, f1));
        if freshness_narrows(f1, f2) && freshness_narrows(f2, f3) {
            prop_assert!(freshness_narrows(f1, f3));
        }
        prop_assert!(!freshness_narrows(
            FreshnessContract::ServeAndName,
            FreshnessContract::RequireFreshProof { max_age_ms }
        ), "expected RequireFreshProof");
    }

    /// Property 5: `QueryCapTerms::attenuate` is strictly monotone across expiry,
    /// freshness contract, and read mode, preserving `namespace` on success.
    #[test]
    fn prop_query_cap_terms_attenuation_is_monotone_and_rejects_widening(
        parent_exp in 100_u64..=10_000_u64,
        child_exp in 100_u64..=10_000_u64,
        parent_freshness in arb_freshness_contract(),
        child_freshness in arb_freshness_contract(),
        parent_mode in arb_read_mode(),
        child_mode in arb_read_mode(),
    ) {
        let snapshot = test_snapshot();
        let Ok(query) = test_query() else {
            prop_assert!(false, "test_query construction failed");
            return Ok(());
        };
        let cap = QueryCap::issue_for_snapshot(test_graph(7), &query, &snapshot, parent_exp);
        let terms = QueryCapTerms::new(cap, "notes", parent_freshness, parent_mode);

        let result = terms.attenuate(Narrowing {
            expires_at: Some(child_exp),
            freshness: Some(child_freshness),
            mode: Some(child_mode),
        });

        let exp_ok = child_exp <= parent_exp;
        let fresh_ok = freshness_narrows(child_freshness, parent_freshness);
        let mode_ok = parent_mode.covers(child_mode);

        if exp_ok && fresh_ok && mode_ok {
            match result {
                Ok(child) => {
                    prop_assert_eq!(child.namespace, "notes");
                    prop_assert_eq!(child.freshness, child_freshness);
                    prop_assert_eq!(child.mode, child_mode);
                    prop_assert_eq!(child.cap.expires_at, child_exp);
                }
                Err(err) => {
                    prop_assert!(false, "expected valid attenuation, got {err}");
                }
            }
        } else if !exp_ok {
            prop_assert!(matches!(result, Err(TermsAttenuateError::Expiry(_))));
        } else if !fresh_ok {
            prop_assert!(matches!(
                result,
                Err(TermsAttenuateError::LooserFreshness { .. })
            ), "expected LooserFreshness");
        } else {
            prop_assert_eq!(result, Err(TermsAttenuateError::WiderMode));
        }
    }

    /// Property 6: `serve_terms` enforces deterministic pre-engine check
    /// precedence (expiry -> mode -> namespace -> freshness) and serves valid
    /// reads cleanly under `ServeAndName`.
    #[test]
    fn prop_query_cap_terms_serve_terms_check_precedence_and_roundtrip(
        expires_at in 50_u64..=500_u64,
        now_secs in 0_u64..=600_u64,
        grant_mode in arb_read_mode(),
        req_mode in arb_read_mode(),
        ns_match in any::<bool>(),
        revision in 1_u64..=100_u64,
        seq in 1_u64..=1_000_u64,
    ) {
        let snapshot = test_snapshot();
        let Ok(query) = test_query() else {
            prop_assert!(false, "test_query construction failed");
            return Ok(());
        };
        let cap = QueryCap::issue_for_snapshot(test_graph(7), &query, &snapshot, expires_at);
        let terms = QueryCapTerms::new(cap, "alpha", FreshnessContract::ServeAndName, grant_mode);
        let view_ns = if ns_match { "alpha" } else { "beta" };
        let view = PolicyView {
            namespace: view_ns.to_owned(),
            policy_revision: revision,
            journal_seq: seq,
            confirmed_at_ms: Some(1_000),
        };
        let ctx = ReadContext {
            view: &view,
            presented: None,
            requested: req_mode,
            now_secs,
            now_ms: 2_000,
        };

        let served = serve_terms(&terms, &query, &snapshot, &Profile::INITIAL, ctx);
        if now_secs >= expires_at {
            prop_assert_eq!(served.err(), Some(TermsServeError::Cap(ServeError::Expired)));
        } else if !grant_mode.covers(req_mode) {
            prop_assert_eq!(served.err(), Some(TermsServeError::LiveNotGranted));
        } else if !ns_match {
            prop_assert_eq!(
                served.err(),
                Some(TermsServeError::ViewNamespace {
                    cap: "alpha".to_owned(),
                    view: "beta".to_owned(),
                })
            );
        } else {
            match served {
                Ok(read) => {
                    prop_assert!(read.complete);
                    prop_assert_eq!(read.position.namespace, "alpha");
                    prop_assert_eq!(read.position.policy_revision, revision);
                    prop_assert_eq!(read.position.journal_seq, seq);
                }
                Err(err) => {
                    prop_assert!(false, "expected serve_terms success, got {err}");
                }
            }
        }
    }

    /// Property 7: `Appeal::file` partitions all 18 `Power::ALL` variants by
    /// `Authority` and enforces exact inclusive window bounds
    /// `[decided_at_ms, decided_at_ms.saturating_add(appeal_window_ms)]`.
    #[test]
    fn prop_constitution_workflow_appeal_authority_and_window_bounds(
        power_idx in 0_usize..Power::ALL.len(),
        decided_at_ms in 1_000_u64..=10_000_000_u64,
        delta_kind in 0_u8..4_u8,
    ) {
        let charter = Charter::default();
        let power = Power::ALL[power_idx];
        let decision = AppealedDecision {
            power,
            decided_at_ms,
        };
        let now_ms = match delta_kind {
            0 => decided_at_ms.saturating_sub(1),
            1 => decided_at_ms,
            2 => decided_at_ms.saturating_add(charter.appeal_window_ms),
            _ => decided_at_ms
                .saturating_add(charter.appeal_window_ms)
                .saturating_add(1),
        };

        let filed = Appeal::file(&charter, decision, now_ms);
        match power.authority() {
            Authority::HostOperator => {
                prop_assert_eq!(filed, Err(AppealError::HostDecision));
            }
            Authority::WorldAdmin => {
                prop_assert_eq!(filed, Err(AppealError::AdminDecision));
            }
            Authority::Invariant => {
                prop_assert_eq!(filed, Err(AppealError::InvariantDecision));
            }
            Authority::Community => {
                let in_window = now_ms >= decided_at_ms
                    && now_ms <= decided_at_ms.saturating_add(charter.appeal_window_ms);
                if in_window {
                    match filed {
                        Ok(appeal) => {
                            prop_assert_eq!(appeal.status(), AppealStatus::Open { level: 1 });
                            prop_assert_eq!(appeal.filed_at_ms(), now_ms);
                            prop_assert_eq!(appeal.decision(), decision);
                        }
                        Err(err) => {
                            prop_assert!(false, "expected appeal to file, got {err}");
                        }
                    }
                } else {
                    prop_assert_eq!(filed, Err(AppealError::OutsideWindow));
                }
            }
        }
    }

    /// Property 8: `Appeal::decide` escalates strictly one level at a time up to
    /// `charter.appeal_levels`, closes immediately on reversal, and locks
    /// terminal states against further decisions.
    #[test]
    fn prop_constitution_workflow_appeal_escalation_and_terminal_lock(
        levels in 1_u8..=5_u8,
        reversals in proptest::collection::vec(any::<bool>(), 1..=8),
    ) {
        let mut charter = Charter::default();
        charter.appeal_levels = levels;
        let decision = AppealedDecision {
            power: Power::ContentRules,
            decided_at_ms: 1_000,
        };
        let Ok(mut appeal) = Appeal::file(&charter, decision, 1_500) else {
            prop_assert!(false, "valid community appeal should file");
            return Ok(());
        };

        let mut expected_level = 1_u8;
        let mut closed = false;
        for reverse in reversals {
            let outcome = appeal.decide(&charter, reverse);
            if closed {
                prop_assert_eq!(outcome, Err(AppealError::AlreadyClosed));
            } else if reverse {
                prop_assert_eq!(outcome, Ok(AppealStatus::Reversed));
                prop_assert_eq!(appeal.status(), AppealStatus::Reversed);
                closed = true;
            } else if expected_level >= levels {
                prop_assert_eq!(outcome, Ok(AppealStatus::Upheld));
                prop_assert_eq!(appeal.status(), AppealStatus::Upheld);
                closed = true;
            } else {
                expected_level += 1;
                prop_assert_eq!(outcome, Ok(AppealStatus::Open { level: expected_level }));
                prop_assert_eq!(appeal.status(), AppealStatus::Open { level: expected_level });
            }
        }
    }

    /// Property 9: `PreApprovalQueue` publishes directly when disabled, counts
    /// distinct reviewers idempotently when enabled, rejects duplicates and
    /// empty reviewers, and keeps `Published`/`Rejected` terminal.
    #[test]
    fn prop_constitution_workflow_pre_approval_queue_distinct_reviewers_and_terminals(
        pre_approval in any::<bool>(),
        required in 1_u8..=4_u8,
        sub_id in 1_u64..=10_000_u64,
        reviewer_indices in proptest::collection::vec(0_u8..6_u8, 1..=10),
    ) {
        let mut charter = Charter::default();
        charter.pre_approval = pre_approval;
        charter.pre_approval_reviewers = required;

        let mut queue = PreApprovalQueue::new();
        let initial = queue.submit(&charter, sub_id);
        prop_assert_eq!(
            queue.submit(&charter, sub_id),
            Err(QueueError::DuplicateSubmission)
        );

        if !pre_approval {
            prop_assert_eq!(initial, Ok(QueueState::PublishedDirectly));
            prop_assert!(queue.is_published(sub_id));
            prop_assert_eq!(
                queue.approve(&charter, sub_id, "rev-0"),
                Err(QueueError::NotQueued)
            );
            prop_assert_eq!(queue.reject(sub_id, "rev-0"), Err(QueueError::NotQueued));
        } else {
            prop_assert_eq!(
                initial,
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

            let mut distinct = std::collections::BTreeSet::new();
            let mut published = false;
            for idx in reviewer_indices {
                let reviewer = format!("rev-{idx}");
                let res = queue.approve(&charter, sub_id, &reviewer);
                if published {
                    prop_assert_eq!(res, Err(QueueError::NotQueued));
                } else {
                    distinct.insert(idx);
                    if distinct.len() >= usize::from(required) {
                        prop_assert_eq!(res, Ok(QueueState::Published));
                        prop_assert!(queue.is_published(sub_id));
                        published = true;
                    } else {
                        let expected_count = u8::try_from(distinct.len()).unwrap_or(u8::MAX);
                        prop_assert_eq!(
                            res,
                            Ok(QueueState::Queued {
                                approvals: expected_count,
                                required,
                            })
                        );
                        prop_assert!(!queue.is_published(sub_id));
                    }
                }
            }
            if published {
                prop_assert_eq!(queue.reject(sub_id, "rev-late"), Err(QueueError::NotQueued));
            }
        }
    }

    /// Property 10: Cross-module composition across `platform_performance`,
    /// `query_cap_terms`, and `constitution_workflow`: an end-to-end gated
    /// publication/read flow succeeds iff host throughput meets budget,
    /// attenuated query terms serve cleanly, and the charter queue publishes.
    #[test]
    fn prop_xmod_perf_budget_query_terms_and_pre_approval_gate_composition(
        observed_ups in 1_u64..=200_000_u64,
        required_ups in 1_u64..=200_000_u64,
        parent_exp in 200_u64..=1_000_u64,
        child_exp in 200_u64..=1_000_u64,
        now_secs in 1_u64..=1_200_u64,
        reject_first in any::<bool>(),
    ) {
        let key = signing_key_from_seed(99);
        let decl = signed_declaration(&key);
        let ev = make_evidence(&decl, "prod-host-1", hex_digest_64(9), observed_ups, 8, 2_000);
        let signed = SignedPlatformPerformanceEvidence::sign(ev, &key);
        let perf_ok = assess_update_budget(&decl, Some(&signed), "prod-host-1", required_ups)
            .meets_budget();
        prop_assert_eq!(perf_ok, observed_ups >= required_ups);

        let snapshot = test_snapshot();
        let Ok(query) = test_query() else {
            prop_assert!(false, "test_query construction failed");
            return Ok(());
        };
        let cap = QueryCap::issue_for_snapshot(test_graph(7), &query, &snapshot, parent_exp);
        let parent_terms = QueryCapTerms::new(
            cap,
            "world",
            FreshnessContract::ServeAndName,
            ReadMode::Live,
        );
        let view = PolicyView {
            namespace: "world".to_owned(),
            policy_revision: 1,
            journal_seq: 1,
            confirmed_at_ms: Some(1_000),
        };
        let read_ok = match parent_terms.attenuate(Narrowing {
            expires_at: Some(child_exp),
            freshness: None,
            mode: Some(ReadMode::OneShot),
        }) {
            Ok(child_terms) => serve_terms(
                &child_terms,
                &query,
                &snapshot,
                &Profile::INITIAL,
                ReadContext {
                    view: &view,
                    presented: None,
                    requested: ReadMode::OneShot,
                    now_secs,
                    now_ms: 2_000,
                },
            )
            .is_ok(),
            Err(_) => false,
        };
        prop_assert_eq!(read_ok, child_exp <= parent_exp && now_secs < child_exp);

        let mut charter = Charter::default();
        charter.pre_approval = true;
        charter.pre_approval_reviewers = 2;
        let mut queue = PreApprovalQueue::new();
        let _ = queue.submit(&charter, 77);
        let queue_ok = if reject_first {
            let _ = queue.reject(77, "mod-a");
            queue.is_published(77)
        } else {
            let _ = queue.approve(&charter, 77, "mod-a");
            let _ = queue.approve(&charter, 77, "mod-b");
            queue.is_published(77)
        };
        prop_assert_eq!(queue_ok, !reject_first);

        let all_gates_pass = perf_ok && read_ok && queue_ok;
        prop_assert_eq!(
            all_gates_pass,
            (observed_ups >= required_ups)
                && (child_exp <= parent_exp)
                && (now_secs < child_exp)
                && !reject_first
        );
    }
}
