//! Pass 5 property-based audit suite for `id_store::namespace_binding_resolution` (run `034330`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-31T03:43:30Z
//! - Local timestamp: 2026-12-30T21:43:30-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-31T03:43:30Z|2026-12-30T21:43:30-06:00`
//! - Refs: #20785

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::namespace_binding::{
    BindingComparison, BindingMode, LogicalObjectId, NamespaceBinding, OpenedNamespaceBinding,
};
use id_core::signed_envelope::LogicalGraphId;
use id_store::name_candidates::{ComparisonProfile, NameCandidateError, NamePath};
use id_store::namespace_binding_resolution::{
    BindingUpstream, resolve_priority_bindings, resolve_quorum_bindings,
};
use id_store::resolution_chain::QuorumPolicy;
use proptest::prelude::*;

fn err_case(err: impl std::fmt::Debug) -> TestCaseError {
    TestCaseError::fail(format!("unexpected error: {err:?}"))
}

fn pubkey(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn signed_binding(
    seed: u8,
    namespace_id: LogicalGraphId,
    components: &[String],
    comparison: BindingComparison,
    target_byte: u8,
    lease_expires_at: u64,
) -> Result<OpenedNamespaceBinding, TestCaseError> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let record = NamespaceBinding::new(
        namespace_id,
        components.to_vec(),
        comparison,
        LogicalObjectId::new([target_byte; 32]),
        BindingMode::FollowCurrent,
        None,
        lease_expires_at,
        None,
    )
    .map_err(err_case)?;
    record.sign(&format!("pub-{seed}"), &key).map_err(err_case)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_nfkc_case_fold_equivalence_and_profile_isolation(
        ns_byte in any::<u8>(),
        seg_a in "[a-z]{2,8}",
        seg_b in "[a-z]{2,8}",
        target_byte in 1u8..=200,
        now in 1u64..=5_000,
    ) {
        let ns = LogicalGraphId::new([ns_byte; 32]);
        let expires = now + 100;
        let lower_path = vec![seg_a.clone(), seg_b.clone()];
        let upper_path = vec![seg_a.to_ascii_uppercase(), seg_b.to_ascii_uppercase()];

        let fold_binding = signed_binding(
            1,
            ns,
            &lower_path,
            BindingComparison::NfkcCaseFold,
            target_byte,
            expires,
        )?;
        let exact_binding = signed_binding(
            2,
            ns,
            &lower_path,
            BindingComparison::Exact,
            target_byte.wrapping_add(1),
            expires,
        )?;
        let allowed = BTreeSet::from([pubkey(1), pubkey(2)]);
        let bindings = [fold_binding.clone(), exact_binding.clone()];
        let upstreams = [BindingUpstream {
            authority: "u1",
            bindings: &bindings,
            authorized_publishers: &allowed,
        }];

        // NfkcCaseFold query with uppercase segments matches only the NfkcCaseFold binding.
        let q_fold = NamePath::new(upper_path.clone(), ComparisonProfile::NfkcCaseFold).map_err(err_case)?;
        let res_fold = resolve_priority_bindings(&ns, &q_fold, now, &upstreams).map_err(err_case)?;
        let matched_fold = res_fold.ok_or_else(|| TestCaseError::fail("expected fold match"))?;
        prop_assert_eq!(matched_fold.candidates.len(), 1);
        prop_assert_eq!(&matched_fold.candidates[0], &fold_binding);

        // Exact query with uppercase segments matches neither binding.
        let q_exact_upper = NamePath::new(upper_path, ComparisonProfile::Exact).map_err(err_case)?;
        let res_exact_upper =
            resolve_priority_bindings(&ns, &q_exact_upper, now, &upstreams).map_err(err_case)?;
        prop_assert_eq!(res_exact_upper, None);

        // Exact query with lowercase segments matches only the Exact binding.
        let q_exact_lower = NamePath::new(lower_path, ComparisonProfile::Exact).map_err(err_case)?;
        let res_exact_lower =
            resolve_priority_bindings(&ns, &q_exact_lower, now, &upstreams).map_err(err_case)?;
        let matched_exact = res_exact_lower.ok_or_else(|| TestCaseError::fail("expected exact match"))?;
        prop_assert_eq!(matched_exact.candidates.len(), 1);
        prop_assert_eq!(&matched_exact.candidates[0], &exact_binding);
    }

    #[test]
    fn prop_quorum_deduplicates_per_upstream_votes_and_enforces_threshold(
        ns_byte in any::<u8>(),
        seg in "[a-z0-9]{2,10}",
        target_byte in 1u8..=250,
        dup_count in 2usize..=4,
        now in 10u64..=5_000,
    ) {
        let ns = LogicalGraphId::new([ns_byte; 32]);
        let path = vec![seg];
        let query = NamePath::new(path.clone(), ComparisonProfile::Exact).map_err(err_case)?;
        let expires = now + 50;

        // Upstream 1 holds `dup_count` distinct signed bindings for the same target.
        let mut u1_bindings = Vec::with_capacity(dup_count);
        let mut u1_allowed = BTreeSet::new();
        for idx in 1..=dup_count {
            let seed = u8::try_from(idx).map_err(err_case)?;
            u1_bindings.push(signed_binding(
                seed,
                ns,
                &path,
                BindingComparison::Exact,
                target_byte,
                expires,
            )?);
            u1_allowed.insert(pubkey(seed));
        }

        let u2_allowed = BTreeSet::from([pubkey(9)]);
        let empty: [OpenedNamespaceBinding; 0] = [];
        let policy_2 = QuorumPolicy::new(2).map_err(err_case)?;

        // With only u1 voting (even multiple times), quorum k=2 is NOT met.
        let upstreams_no_quorum = [
            BindingUpstream {
                authority: "alpha",
                bindings: &u1_bindings,
                authorized_publishers: &u1_allowed,
            },
            BindingUpstream {
                authority: "beta",
                bindings: &empty,
                authorized_publishers: &u2_allowed,
            },
        ];
        let no_quorum = resolve_quorum_bindings(&ns, &query, now, &upstreams_no_quorum, policy_2)
            .map_err(err_case)?;
        prop_assert_eq!(no_quorum, None);

        // Threshold > upstreams.len() must return NameCandidateError::Invalid.
        let policy_3 = QuorumPolicy::new(3).map_err(err_case)?;
        prop_assert!(matches!(
            resolve_quorum_bindings(&ns, &query, now, &upstreams_no_quorum, policy_3),
            Err(NameCandidateError::Invalid(_))
        ));

        // Adding a valid vote on beta satisfies k=2 and preserves all candidates.
        let u2_bindings = [signed_binding(
            9,
            ns,
            &path,
            BindingComparison::Exact,
            target_byte,
            expires,
        )?];
        let upstreams_quorum = [
            BindingUpstream {
                authority: "alpha",
                bindings: &u1_bindings,
                authorized_publishers: &u1_allowed,
            },
            BindingUpstream {
                authority: "beta",
                bindings: &u2_bindings,
                authorized_publishers: &u2_allowed,
            },
        ];
        let matched = resolve_quorum_bindings(&ns, &query, now, &upstreams_quorum, policy_2)
            .map_err(err_case)?
            .ok_or_else(|| TestCaseError::fail("expected quorum match"))?;
        prop_assert_eq!(matched.target, LogicalObjectId::new([target_byte; 32]));
        prop_assert_eq!(
            matched.agreeing_authorities,
            vec!["alpha".to_owned(), "beta".to_owned()]
        );
        prop_assert_eq!(matched.candidates.len(), dup_count + 1);
    }

    #[test]
    fn prop_priority_and_quorum_permutation_and_tiebreak_determinism(
        ns_byte in any::<u8>(),
        seg in "[a-z]{2,8}",
        t1 in 1u8..=100,
        t2 in 101u8..=200,
        now in 1u64..=5_000,
    ) {
        let ns = LogicalGraphId::new([ns_byte; 32]);
        let path = vec![seg];
        let query = NamePath::new(path.clone(), ComparisonProfile::Exact).map_err(err_case)?;
        let expires = now + 200;

        let b1 = signed_binding(1, ns, &path, BindingComparison::Exact, t1, expires)?;
        let b2 = signed_binding(2, ns, &path, BindingComparison::Exact, t2, expires)?;
        let b3 = signed_binding(3, ns, &path, BindingComparison::Exact, t1, expires)?;
        let b4 = signed_binding(4, ns, &path, BindingComparison::Exact, t2, expires)?;

        let allow_u1 = BTreeSet::from([pubkey(1), pubkey(2)]);
        let allow_u2 = BTreeSet::from([pubkey(3), pubkey(4)]);

        let u1_fwd = [b1.clone(), b2.clone()];
        let u1_rev = [b2, b1];
        let u2_fwd = [b3.clone(), b4.clone()];
        let u2_rev = [b4, b3];

        let ups_fwd = [
            BindingUpstream {
                authority: "first",
                bindings: &u1_fwd,
                authorized_publishers: &allow_u1,
            },
            BindingUpstream {
                authority: "second",
                bindings: &u2_fwd,
                authorized_publishers: &allow_u2,
            },
        ];
        let ups_rev = [
            BindingUpstream {
                authority: "first",
                bindings: &u1_rev,
                authorized_publishers: &allow_u1,
            },
            BindingUpstream {
                authority: "second",
                bindings: &u2_rev,
                authorized_publishers: &allow_u2,
            },
        ];

        let prio_fwd = resolve_priority_bindings(&ns, &query, now, &ups_fwd).map_err(err_case)?;
        let prio_rev = resolve_priority_bindings(&ns, &query, now, &ups_rev).map_err(err_case)?;
        prop_assert_eq!(&prio_fwd, &prio_rev);

        let policy_2 = QuorumPolicy::new(2).map_err(err_case)?;
        let q_fwd = resolve_quorum_bindings(&ns, &query, now, &ups_fwd, policy_2).map_err(err_case)?;
        let q_rev = resolve_quorum_bindings(&ns, &query, now, &ups_rev, policy_2).map_err(err_case)?;
        prop_assert_eq!(&q_fwd, &q_rev);
        let winner = q_fwd.ok_or_else(|| TestCaseError::fail("expected tied quorum winner"))?;
        // Both targets have identical priority indices [0, 1], so smaller target bytes win.
        prop_assert_eq!(winner.target, LogicalObjectId::new([t1; 32]));
    }

    #[test]
    fn prop_boundary_lease_liveness_and_allowlist_filtering(
        ns_a_byte in 1u8..=120,
        ns_b_byte in 121u8..=240,
        seg in "[a-z]{2,8}",
        expires_at in 2u64..=10_000,
    ) {
        let ns_a = LogicalGraphId::new([ns_a_byte; 32]);
        let ns_b = LogicalGraphId::new([ns_b_byte; 32]);
        let path = vec![seg];
        let query = NamePath::new(path.clone(), ComparisonProfile::Exact).map_err(err_case)?;

        let b = [signed_binding(1, ns_a, &path, BindingComparison::Exact, 42, expires_at)?];
        let allowed = BTreeSet::from([pubkey(1)]);
        let wrong_allowed = BTreeSet::from([pubkey(2)]);
        let policy_1 = QuorumPolicy::new(1).map_err(err_case)?;

        let up_ok = [BindingUpstream {
            authority: "u",
            bindings: &b,
            authorized_publishers: &allowed,
        }];
        let up_unauth = [BindingUpstream {
            authority: "u",
            bindings: &b,
            authorized_publishers: &wrong_allowed,
        }];

        // Live at expires_at - 1, expired at expires_at.
        prop_assert!(resolve_priority_bindings(&ns_a, &query, expires_at - 1, &up_ok).map_err(err_case)?.is_some());
        prop_assert!(resolve_quorum_bindings(&ns_a, &query, expires_at - 1, &up_ok, policy_1).map_err(err_case)?.is_some());
        prop_assert!(resolve_priority_bindings(&ns_a, &query, expires_at, &up_ok).map_err(err_case)?.is_none());
        prop_assert!(resolve_quorum_bindings(&ns_a, &query, expires_at, &up_ok, policy_1).map_err(err_case)?.is_none());

        // Unauthorized publisher and foreign namespace never match.
        prop_assert!(resolve_priority_bindings(&ns_a, &query, expires_at - 1, &up_unauth).map_err(err_case)?.is_none());
        prop_assert!(resolve_priority_bindings(&ns_b, &query, expires_at - 1, &up_ok).map_err(err_case)?.is_none());
    }
}
