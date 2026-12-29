//! Wire-contract integration and property tests for `id_caps::cap_agreement`
//! (`WANTS_PROTOCOL.md` / `cap_agreement.rs` session agreement & policy contract).

use std::collections::BTreeMap;

use id_caps::cap_agreement::{
    AgreementVerificationError, ApprovalDecision, ConsentTrigger, InspectionError,
    ParamChangeDirection, RemediationActionKind, RemediationActor,
    SESSION_AGREEMENT_SCHEMA_VERSION, SessionAgreementError, SessionCapInspection,
    SessionCapabilityAgreement, SilentNarrowingPolicy, compare_param, diff_agreements,
    evaluate_approval_policy, remediate_shortfall,
};
use id_caps::cap_expr::{EvalOutcome, NarrowedCapGrant, ParamVal, ShortfallNode, ShortfallReason};
use proptest::prelude::*;

fn outcome_with_caps(caps: &[&str]) -> EvalOutcome {
    let mut granted = BTreeMap::new();
    for &cap in caps {
        granted.insert(
            cap.to_owned(),
            NarrowedCapGrant {
                cap: cap.to_owned(),
                params: BTreeMap::new(),
            },
        );
    }
    EvalOutcome::Satisfied {
        granted,
        optional_status: Vec::new(),
        agreement_digest: [0x22; 32],
    }
}

fn make_agreement(caps: &[&str], seq: u64) -> Option<SessionCapabilityAgreement> {
    let outcome = outcome_with_caps(caps);
    SessionCapabilityAgreement::from_outcome(
        "world-alpha",
        "sha256:release-v1",
        "web",
        &outcome,
        vec![
            "spec-z".to_owned(),
            "spec-a".to_owned(),
            "spec-z".to_owned(),
        ],
        Some([0x33; 32]),
        seq,
    )
    .ok()
}

#[test]
fn session_agreement_construction_integrity_and_peer_confirmation() {
    let outcome = outcome_with_caps(&["time.now", "chat.say"]);

    assert_eq!(
        SessionCapabilityAgreement::from_outcome(
            "  ",
            "sha256:r",
            "web",
            &outcome,
            vec![],
            None,
            1
        ),
        Err(SessionAgreementError::EmptyField { field: "world_id" })
    );
    assert_eq!(
        SessionCapabilityAgreement::from_outcome("w", "", "web", &outcome, vec![], None, 1),
        Err(SessionAgreementError::EmptyField {
            field: "release_digest"
        })
    );
    assert_eq!(
        SessionCapabilityAgreement::from_outcome("w", "sha256:r", "\t", &outcome, vec![], None, 1),
        Err(SessionAgreementError::EmptyField {
            field: "client_platform"
        })
    );

    let unsat = EvalOutcome::Unsatisfied {
        shortfall: ShortfallNode::Atom {
            cap: "http.fetch".to_owned(),
            param: None,
            reason: ShortfallReason::NotOfferedByHost,
            detail: "excluded".to_owned(),
        },
    };
    assert!(matches!(
        SessionCapabilityAgreement::from_outcome("w", "sha256:r", "web", &unsat, vec![], None, 1),
        Err(SessionAgreementError::Unsatisfied(refusal)) if !refusal.remediations.is_empty()
    ));

    let Some(base) = make_agreement(&["time.now", "chat.say"], 10) else {
        assert!(make_agreement(&["time.now", "chat.say"], 10).is_some());
        return;
    };
    assert_eq!(base.schema_version, SESSION_AGREEMENT_SCHEMA_VERSION);
    assert_eq!(base.active_specializations, vec!["spec-a", "spec-z"]);
    assert_eq!(base.agreement_hash_hex().len(), 64);
    assert_eq!(base.verify_integrity(), Ok(()));
    assert_eq!(base.matches_peer(&base.clone()), Ok(()));

    // Peer with different seq triggers PeerMismatch.
    let Some(other_seq) = make_agreement(&["time.now", "chat.say"], 11) else {
        assert!(make_agreement(&["time.now", "chat.say"], 11).is_some());
        return;
    };
    assert!(matches!(
        base.matches_peer(&other_seq),
        Err(AgreementVerificationError::PeerMismatch { .. })
    ));

    // Unsupported schema version.
    let mut bad_ver = base.clone();
    bad_ver.schema_version = 2;
    assert_eq!(
        bad_ver.verify_integrity(),
        Err(AgreementVerificationError::UnsupportedSchemaVersion { found: 2 })
    );

    // Grant key mismatch.
    let mut bad_key = base.clone();
    bad_key.granted.insert(
        "wrong.key".to_owned(),
        NarrowedCapGrant {
            cap: "time.now".to_owned(),
            params: BTreeMap::new(),
        },
    );
    assert!(matches!(
        bad_key.verify_integrity(),
        Err(AgreementVerificationError::GrantKeyMismatch { .. })
    ));

    // Uncanonical (unsorted) specializations.
    let mut bad_specs = base.clone();
    bad_specs.active_specializations = vec!["spec-z".to_owned(), "spec-a".to_owned()];
    assert_eq!(
        bad_specs.verify_integrity(),
        Err(AgreementVerificationError::UncanonicalSpecializations)
    );

    // Tampered digest.
    let mut tampered = base;
    tampered.agreement_hash[0] ^= 0xFF;
    assert!(matches!(
        tampered.verify_integrity(),
        Err(AgreementVerificationError::DigestMismatch { .. })
    ));
}

#[test]
fn session_cap_inspection_fails_closed_on_ungranted_or_tampered() {
    let Some(agreement) = make_agreement(&["time.now"], 7) else {
        assert!(make_agreement(&["time.now"], 7).is_some());
        return;
    };

    let mut counts = BTreeMap::new();
    counts.insert("time.now".to_owned(), 5);
    let ok_inspect = SessionCapInspection {
        agreement: agreement.clone(),
        invocation_counts: counts.clone(),
    };
    assert_eq!(ok_inspect.verify(), Ok(()));

    counts.insert("http.fetch".to_owned(), 1);
    let ungranted = SessionCapInspection {
        agreement: agreement.clone(),
        invocation_counts: counts,
    };
    assert_eq!(
        ungranted.verify(),
        Err(InspectionError::UngrantedCapabilityInvoked {
            cap: "http.fetch".to_owned()
        })
    );

    let mut bad_agreement = agreement;
    bad_agreement.agreement_hash = [0x00; 32];
    let tampered_inspect = SessionCapInspection {
        agreement: bad_agreement,
        invocation_counts: BTreeMap::new(),
    };
    assert!(matches!(
        tampered_inspect.verify(),
        Err(InspectionError::InvalidAgreement(
            AgreementVerificationError::DigestMismatch { .. }
        ))
    ));
}

#[test]
fn compare_param_lattice_covers_upper_lower_http_and_fail_closed_sideways() {
    // time.tick.min_interval_ms: higher minimum interval is strictly narrower.
    assert_eq!(
        compare_param(
            "time.tick",
            "min_interval_ms",
            Some(&ParamVal::Int(100)),
            Some(&ParamVal::Int(500)),
        ),
        ParamChangeDirection::Narrowed
    );
    assert_eq!(
        compare_param(
            "time.tick",
            "min_interval_ms",
            Some(&ParamVal::Int(500)),
            Some(&ParamVal::Int(100)),
        ),
        ParamChangeDirection::Widened
    );

    // http.fetch.max_bytes: lower upper bound is strictly narrower.
    assert_eq!(
        compare_param(
            "http.fetch",
            "max_bytes",
            Some(&ParamVal::Int(4096)),
            Some(&ParamVal::Int(1024)),
        ),
        ParamChangeDirection::Narrowed
    );
    assert_eq!(
        compare_param(
            "http.fetch",
            "max_bytes",
            Some(&ParamVal::Int(1024)),
            Some(&ParamVal::Int(4096)),
        ),
        ParamChangeDirection::Widened
    );

    // http.fetch.allow: adding allowlist narrows; removing widens; subset narrows; disjoint is sideways.
    let one = ParamVal::StrList(vec!["api.example.com:443".to_owned()]);
    let two = ParamVal::StrList(vec![
        "api.example.com:443".to_owned(),
        "cdn.example.com:443".to_owned(),
    ]);
    let other = ParamVal::StrList(vec!["other.example.net:443".to_owned()]);
    let invalid_url = ParamVal::StrList(vec!["https://api.example.com".to_owned()]);
    assert_eq!(
        compare_param("http.fetch", "allow", None, Some(&one)),
        ParamChangeDirection::Narrowed
    );
    assert_eq!(
        compare_param("http.fetch", "allow", Some(&one), None),
        ParamChangeDirection::Widened
    );
    assert_eq!(
        compare_param("http.fetch", "allow", Some(&two), Some(&one)),
        ParamChangeDirection::Narrowed
    );
    assert_eq!(
        compare_param("http.fetch", "allow", Some(&one), Some(&two)),
        ParamChangeDirection::Widened
    );
    assert_eq!(
        compare_param("http.fetch", "allow", Some(&one), Some(&other)),
        ParamChangeDirection::Sideways
    );
    assert_eq!(
        compare_param("http.fetch", "allow", Some(&one), Some(&invalid_url)),
        ParamChangeDirection::Sideways
    );

    // Unknown parameter keys fail closed to Sideways when differing, Unchanged when equal.
    assert_eq!(
        compare_param(
            "chat.say",
            "unknown_param",
            Some(&ParamVal::Int(1)),
            Some(&ParamVal::Int(1)),
        ),
        ParamChangeDirection::Unchanged
    );
    assert_eq!(
        compare_param(
            "chat.say",
            "unknown_param",
            Some(&ParamVal::Int(1)),
            Some(&ParamVal::Int(2)),
        ),
        ParamChangeDirection::Sideways
    );
}

#[test]
fn remediate_shortfall_covers_actors_actions_and_alternative_branch_flags() {
    let leaf = |cap: &str, reason: ShortfallReason| ShortfallNode::Atom {
        cap: cap.to_owned(),
        param: None,
        reason,
        detail: "test-detail".to_owned(),
    };

    let tree = ShortfallNode::AllOfFailed {
        children: vec![
            leaf("http.fetch", ShortfallReason::NotOfferedByHost),
            ShortfallNode::AnyOfNoneMatched {
                attempted: vec![
                    leaf("client.notify", ShortfallReason::NotOfferedByClient),
                    leaf("loc.position", ShortfallReason::DeniedByUser),
                ],
            },
            leaf("bad.cap", ShortfallReason::UnknownCapability),
        ],
    };

    let rems = remediate_shortfall(&tree);
    assert_eq!(rems.len(), 4);

    assert_eq!(rems[0].actor, RemediationActor::HostOperator);
    assert_eq!(
        rems[0].action,
        RemediationActionKind::RequestHostCeilingAllowance
    );
    assert!(!rems[0].alternative_branch);

    assert_eq!(rems[1].actor, RemediationActor::ClientShell);
    assert_eq!(rems[1].action, RemediationActionKind::SwitchClientPlatform);
    assert!(rems[1].alternative_branch);

    assert_eq!(rems[2].actor, RemediationActor::UserPolicy);
    assert_eq!(rems[2].action, RemediationActionKind::ReviewUserDenial);
    assert!(rems[2].alternative_branch);

    assert_eq!(rems[3].actor, RemediationActor::AppAuthor);
    assert_eq!(
        rems[3].action,
        RemediationActionKind::FixUnknownOrInvalidManifest
    );
    assert!(!rems[3].alternative_branch);
}

#[test]
fn evaluate_approval_policy_silent_narrowing_widening_and_integrity_fail_closed() {
    let Some(base) = make_agreement(&["time.now", "chat.say"], 1) else {
        assert!(make_agreement(&["time.now", "chat.say"], 1).is_some());
        return;
    };
    let Some(narrower) = make_agreement(&["time.now"], 2) else {
        assert!(make_agreement(&["time.now"], 2).is_some());
        return;
    };
    let Some(wider) = make_agreement(&["time.now", "chat.say", "kv.get"], 3) else {
        assert!(make_agreement(&["time.now", "chat.say", "kv.get"], 3).is_some());
        return;
    };

    let default_policy = SilentNarrowingPolicy::default();

    // Equivalent auto-approves under default policy.
    let eq_dec = evaluate_approval_policy(&base, &base, None, None, None, &default_policy);
    assert!(eq_dec.is_auto_approved());
    assert!(matches!(
        eq_dec,
        ApprovalDecision::AutoApproveEquivalent { .. }
    ));

    // Strict narrowing auto-approves with must_rebaseline = true.
    let narrow_dec = evaluate_approval_policy(&base, &narrower, None, None, None, &default_policy);
    assert!(narrow_dec.is_auto_approved());
    assert!(matches!(
        narrow_dec,
        ApprovalDecision::AutoApproveSilentNarrowing {
            must_rebaseline: true,
            ..
        }
    ));
    let narrow_diff = diff_agreements(&base, &narrower, None);
    assert!(narrow_diff.has_narrowing());
    assert!(!narrow_diff.has_widening());
    assert_eq!(narrow_diff.removed_caps(), vec!["chat.say"]);

    // Adding a capability forces explicit consent with CapabilityAdded.
    let wide_dec = evaluate_approval_policy(&base, &wider, None, None, None, &default_policy);
    assert!(!wide_dec.is_auto_approved());
    assert!(matches!(
        wide_dec,
        ApprovalDecision::RequireExplicitConsent { ref triggers, .. }
            if triggers.contains(&ConsentTrigger::CapabilityAdded {
                cap: "kv.get".to_owned(),
            })
    ));

    // Disabling narrowing auto-approval forces consent.
    let strict_policy = SilentNarrowingPolicy {
        auto_approve_strict_narrowing: false,
        ..default_policy
    };
    let strict_dec = evaluate_approval_policy(&base, &narrower, None, None, None, &strict_policy);
    assert!(matches!(
        strict_dec,
        ApprovalDecision::RequireExplicitConsent { ref triggers, .. }
            if triggers == &[ConsentTrigger::NarrowingPolicyDisabled]
    ));

    // Tampered candidate fails closed with IntegrityInvalid.
    let mut bad_cand = base.clone();
    bad_cand.agreement_hash[0] ^= 0x01;
    let tampered_dec =
        evaluate_approval_policy(&base, &bad_cand, None, None, None, &default_policy);
    assert!(matches!(
        tampered_dec,
        ApprovalDecision::RequireExplicitConsent { ref triggers, .. }
            if triggers.contains(&ConsentTrigger::IntegrityInvalid { side: "candidate" })
    ));
}

proptest! {
    #[test]
    fn prop_agreement_hash_is_deterministic_and_sensitive_to_seq(
        world_id in "[a-z][a-z0-9_-]{1,12}",
        release_digest in "sha256:[0-9a-f]{8,16}",
        platform in "[a-z]{2,10}",
        specs in prop::collection::vec("[a-z0-9_-]{1,10}", 0..5),
        seq1 in 0_u64..10_000,
        seq2 in 0_u64..10_000,
    ) {
        let outcome = outcome_with_caps(&["time.now"]);
        let a1 = SessionCapabilityAgreement::from_outcome(
            &world_id,
            &release_digest,
            &platform,
            &outcome,
            specs.clone(),
            None,
            seq1,
        );
        let a2 = SessionCapabilityAgreement::from_outcome(
            &world_id,
            &release_digest,
            &platform,
            &outcome,
            specs,
            None,
            seq2,
        );
        prop_assert!(a1.is_ok());
        prop_assert!(a2.is_ok());
        if let (Ok(ag1), Ok(ag2)) = (a1, a2) {
            prop_assert_eq!(ag1.verify_integrity(), Ok(()));
            prop_assert_eq!(ag2.verify_integrity(), Ok(()));
            if seq1 == seq2 {
                prop_assert_eq!(ag1.agreement_hash, ag2.agreement_hash);
                prop_assert_eq!(ag1.matches_peer(&ag2), Ok(()));
            } else {
                prop_assert_ne!(ag1.agreement_hash, ag2.agreement_hash);
            }
        }
    }

    #[test]
    fn prop_compare_param_time_tick_min_interval_is_antisymmetric(
        a in 1_i64..=1_000_000,
        b in 1_i64..=1_000_000,
    ) {
        let dir = compare_param(
            "time.tick",
            "min_interval_ms",
            Some(&ParamVal::Int(a)),
            Some(&ParamVal::Int(b)),
        );
        let expected = match b.cmp(&a) {
            std::cmp::Ordering::Greater => ParamChangeDirection::Narrowed,
            std::cmp::Ordering::Less => ParamChangeDirection::Widened,
            std::cmp::Ordering::Equal => ParamChangeDirection::Unchanged,
        };
        prop_assert_eq!(dir, expected);
    }

    #[test]
    fn prop_compare_param_upper_bound_is_antisymmetric(
        a in 0_i64..=1_000_000,
        b in 0_i64..=1_000_000,
    ) {
        let dir = compare_param(
            "http.fetch",
            "max_bytes",
            Some(&ParamVal::Int(a)),
            Some(&ParamVal::Int(b)),
        );
        let expected = match b.cmp(&a) {
            std::cmp::Ordering::Less => ParamChangeDirection::Narrowed,
            std::cmp::Ordering::Greater => ParamChangeDirection::Widened,
            std::cmp::Ordering::Equal => ParamChangeDirection::Unchanged,
        };
        prop_assert_eq!(dir, expected);
    }
}
