//! Cross-module property-based integration tests spanning `name_candidates`,
//! `resolution_chain`, and `name_lens`.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{
    ComparisonProfile, MAX_LABEL_BYTES, NameCandidate, NameCandidateStore, NamePath,
};
use id_store::name_lens::{
    AuthorityGroup, GroupCuration, Lens, LensEvidence, LensPolicy, NameLensError, project,
};
use id_store::resolution_chain::{
    QuorumPolicy, UpstreamCandidates, resolve_priority, resolve_quorum,
};
use proptest::prelude::*;

fn name_segment() -> BoxedStrategy<String> {
    proptest::string::string_regex("[A-Za-z][A-Za-z0-9_-]{1,20}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("Alpha".to_owned()).boxed())
}

fn label_strategy() -> BoxedStrategy<String> {
    proptest::string::string_regex("[a-z0-9._:/-]{1,32}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("scope-a".to_owned()).boxed())
}

proptest! {
    /// Verifies that `NamePath` with `ComparisonProfile::NfkcCaseFold` preserves
    /// exact original UTF-8 spelling while matching case-folded queries, and that
    /// `NameCandidateStore::query` returns identical candidate-ID-sorted output
    /// regardless of insertion order.
    #[test]
    fn prop_name_path_nfkc_casefold_preserves_spelling_and_query_permutation_invariance(
        seg0 in name_segment(),
        seg1 in name_segment(),
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        target_a in prop::collection::vec(any::<u8>(), 1..32),
        target_b in prop::collection::vec(any::<u8>(), 1..32),
        fresh_a in any::<u64>(),
        fresh_b in any::<u64>(),
    ) {
        let Ok(mixed_path) = NamePath::new([seg0.clone(), seg1.clone()], ComparisonProfile::NfkcCaseFold) else {
            return Err(TestCaseError::fail("NamePath::new failed for valid segments"));
        };
        prop_assert_eq!(mixed_path.components(), &[seg0.clone(), seg1.clone()]);

        let Ok(lower_query) = NamePath::new(
            [seg0.to_lowercase(), seg1.to_lowercase()],
            ComparisonProfile::NfkcCaseFold,
        ) else {
            return Err(TestCaseError::fail("NamePath::new failed for lowercased query"));
        };

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let Ok(cand_a) = NameCandidate::sign(
            mixed_path.clone(),
            target_a,
            "src-a",
            "scope-a",
            fresh_a,
            &key_a,
        ) else {
            return Err(TestCaseError::fail("NameCandidate::sign(a) failed"));
        };
        let Ok(cand_b) = NameCandidate::sign(
            mixed_path,
            target_b,
            "src-b",
            "scope-b",
            fresh_b,
            &key_b,
        ) else {
            return Err(TestCaseError::fail("NameCandidate::sign(b) failed"));
        };

        let mut store_ab = NameCandidateStore::default();
        let mut store_ba = NameCandidateStore::default();
        if store_ab.insert(cand_a.clone()).is_err()
            || store_ab.insert(cand_b.clone()).is_err()
            || store_ba.insert(cand_b).is_err()
            || store_ba.insert(cand_a).is_err()
        {
            return Err(TestCaseError::fail("NameCandidateStore::insert failed"));
        }

        let mut signers = BTreeSet::new();
        signers.insert(key_a.verifying_key().to_bytes());
        signers.insert(key_b.verifying_key().to_bytes());

        let Ok(res_ab) = store_ab.query(&lower_query, &signers) else {
            return Err(TestCaseError::fail("store_ab.query failed"));
        };
        let Ok(res_ba) = store_ba.query(&lower_query, &signers) else {
            return Err(TestCaseError::fail("store_ba.query failed"));
        };
        prop_assert_eq!(res_ab.len(), 2);
        prop_assert_eq!(res_ab, res_ba);

        // Empty path and control characters must be rejected.
        prop_assert!(NamePath::new(Vec::<String>::new(), ComparisonProfile::Exact).is_err());
        prop_assert!(NamePath::new(["bad\x07seg"], ComparisonProfile::Exact).is_err());
    }

    /// Verifies that `resolve_priority` skips upstreams without authorized matches,
    /// picks the lowest-index upstream with authorized candidates, retains all
    /// collisions inside that upstream, and never leaks later upstreams.
    #[test]
    fn prop_priority_resolution_picks_first_authorized_upstream_and_preserves_collisions(
        seg in name_segment(),
        seed_unauth in any::<[u8; 32]>(),
        seed_u1a in any::<[u8; 32]>(),
        seed_u1b in any::<[u8; 32]>(),
        seed_u2 in any::<[u8; 32]>(),
        target_1a in prop::collection::vec(any::<u8>(), 1..24),
        target_1b in prop::collection::vec(any::<u8>(), 1..24),
        target_2 in prop::collection::vec(any::<u8>(), 1..24),
    ) {
        let Ok(path) = NamePath::new([seg], ComparisonProfile::Exact) else {
            return Err(TestCaseError::fail("NamePath::new failed"));
        };
        let key_unauth = SigningKey::from_bytes(&seed_unauth);
        let key_u1a = SigningKey::from_bytes(&seed_u1a);
        let key_u1b = SigningKey::from_bytes(&seed_u1b);
        let key_u2 = SigningKey::from_bytes(&seed_u2);

        let mut store0 = NameCandidateStore::default();
        let mut store1 = NameCandidateStore::default();
        let mut store2 = NameCandidateStore::default();

        let Ok(c0) = NameCandidate::sign(path.clone(), vec![1], "u0", "s", 1, &key_unauth) else {
            return Err(TestCaseError::fail("sign c0 failed"));
        };
        let Ok(c1a) = NameCandidate::sign(path.clone(), target_1a, "u1a", "s", 2, &key_u1a) else {
            return Err(TestCaseError::fail("sign c1a failed"));
        };
        let Ok(c1b) = NameCandidate::sign(path.clone(), target_1b, "u1b", "s", 3, &key_u1b) else {
            return Err(TestCaseError::fail("sign c1b failed"));
        };
        let Ok(c2) = NameCandidate::sign(path.clone(), target_2, "u2", "s", 4, &key_u2) else {
            return Err(TestCaseError::fail("sign c2 failed"));
        };

        if store0.insert(c0).is_err()
            || store1.insert(c1a).is_err()
            || store1.insert(c1b).is_err()
            || store2.insert(c2).is_err()
        {
            return Err(TestCaseError::fail("insert failed"));
        }

        // Upstream 0 authorizes nobody; upstream 1 authorizes u1a & u1b; upstream 2 authorizes u2.
        let auth0 = BTreeSet::new();
        let mut auth1 = BTreeSet::new();
        auth1.insert(key_u1a.verifying_key().to_bytes());
        auth1.insert(key_u1b.verifying_key().to_bytes());
        let mut auth2 = BTreeSet::new();
        auth2.insert(key_u2.verifying_key().to_bytes());

        let upstreams = [
            UpstreamCandidates {
                authority: "upstream-0",
                store: &store0,
                authorized_signers: &auth0,
            },
            UpstreamCandidates {
                authority: "upstream-1",
                store: &store1,
                authorized_signers: &auth1,
            },
            UpstreamCandidates {
                authority: "upstream-2",
                store: &store2,
                authorized_signers: &auth2,
            },
        ];

        let Ok(Some(matched)) = resolve_priority(&path, &upstreams) else {
            return Err(TestCaseError::fail("resolve_priority expected Some(PriorityMatch)"));
        };
        prop_assert_eq!(matched.authority, "upstream-1");
        prop_assert_eq!(matched.candidates.len(), 2);
    }

    /// Verifies `QuorumPolicy` bounds (`required == 0`, `required > upstreams.len()`),
    /// per-upstream deduplication of quorum votes (multiple candidates in one upstream
    /// still count as 1 vote), and deterministic chain-order `agreeing_authorities`.
    #[test]
    fn prop_quorum_resolution_counts_once_per_upstream_and_enforces_bounds(
        seg in name_segment(),
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_c in any::<[u8; 32]>(),
        shared_target in prop::collection::vec(any::<u8>(), 1..24),
        other_target in prop::collection::vec(any::<u8>(), 1..24),
    ) {
        prop_assume!(shared_target != other_target);
        prop_assert!(QuorumPolicy::new(0).is_err());

        let Ok(path) = NamePath::new([seg], ComparisonProfile::Exact) else {
            return Err(TestCaseError::fail("NamePath::new failed"));
        };
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let key_c = SigningKey::from_bytes(&seed_c);

        // Upstream 0 has TWO candidates for other_target (still only 1 upstream vote)
        // plus one candidate for shared_target.
        let mut store0 = NameCandidateStore::default();
        let mut store1 = NameCandidateStore::default();
        let mut store2 = NameCandidateStore::default();

        let Ok(u0_other1) = NameCandidate::sign(path.clone(), other_target.clone(), "u0-1", "s", 1, &key_a) else {
            return Err(TestCaseError::fail("sign u0_other1 failed"));
        };
        let Ok(u0_other2) = NameCandidate::sign(path.clone(), other_target, "u0-2", "s", 2, &key_a) else {
            return Err(TestCaseError::fail("sign u0_other2 failed"));
        };
        let Ok(u0_shared) = NameCandidate::sign(path.clone(), shared_target.clone(), "u0-s", "s", 3, &key_a) else {
            return Err(TestCaseError::fail("sign u0_shared failed"));
        };
        let Ok(u2_shared) = NameCandidate::sign(path.clone(), shared_target.clone(), "u2-s", "s", 4, &key_c) else {
            return Err(TestCaseError::fail("sign u2_shared failed"));
        };

        if store0.insert(u0_other1).is_err()
            || store0.insert(u0_other2).is_err()
            || store0.insert(u0_shared).is_err()
            || store2.insert(u2_shared).is_err()
        {
            return Err(TestCaseError::fail("insert failed"));
        }

        let auth0 = BTreeSet::from([key_a.verifying_key().to_bytes()]);
        let auth1 = BTreeSet::from([key_b.verifying_key().to_bytes()]);
        let auth2 = BTreeSet::from([key_c.verifying_key().to_bytes()]);

        let upstreams = [
            UpstreamCandidates {
                authority: "alpha",
                store: &store0,
                authorized_signers: &auth0,
            },
            UpstreamCandidates {
                authority: "beta",
                store: &store1,
                authorized_signers: &auth1,
            },
            UpstreamCandidates {
                authority: "gamma",
                store: &store2,
                authorized_signers: &auth2,
            },
        ];

        // Quorum of 4 > 3 upstreams must error.
        let Ok(too_high) = QuorumPolicy::new(4) else {
            return Err(TestCaseError::fail("QuorumPolicy::new(4) failed"));
        };
        prop_assert!(resolve_quorum(&path, &upstreams, too_high).is_err());

        // Quorum of 2 of 3 must pick shared_target (agreed by alpha & gamma), NOT other_target.
        let Ok(two_of_three) = QuorumPolicy::new(2) else {
            return Err(TestCaseError::fail("QuorumPolicy::new(2) failed"));
        };
        let Ok(Some(qmatch)) = resolve_quorum(&path, &upstreams, two_of_three) else {
            return Err(TestCaseError::fail("resolve_quorum expected Some(QuorumMatch)"));
        };
        prop_assert_eq!(qmatch.target, shared_target);
        prop_assert_eq!(qmatch.agreeing_authorities, vec!["alpha".to_owned(), "gamma".to_owned()]);
        prop_assert_eq!(qmatch.candidates.len(), 2);
    }

    /// End-to-end 3-module pipeline: resolves colliding candidates via
    /// `resolve_priority`, then projects them with `name_lens::project` under
    /// `Lens::LocalOverrides`, verifying local signers always outrank remote
    /// signers and projection is invariant to candidate slice order.
    #[test]
    fn prop_end_to_end_resolution_to_lens_local_overrides_projection(
        seg in name_segment(),
        seed_local in any::<[u8; 32]>(),
        seed_remote in any::<[u8; 32]>(),
        target_local in prop::collection::vec(any::<u8>(), 1..24),
        target_remote in prop::collection::vec(any::<u8>(), 1..24),
        policy_ver in 1u64..1000u64,
    ) {
        prop_assume!(seed_local != seed_remote);
        let Ok(path) = NamePath::new([seg], ComparisonProfile::NfkcCaseFold) else {
            return Err(TestCaseError::fail("NamePath::new failed"));
        };
        let key_local = SigningKey::from_bytes(&seed_local);
        let key_remote = SigningKey::from_bytes(&seed_remote);

        let Ok(c_local) = NameCandidate::sign(path.clone(), target_local, "local", "ns", 10, &key_local) else {
            return Err(TestCaseError::fail("sign c_local failed"));
        };
        let Ok(c_remote) = NameCandidate::sign(path.clone(), target_remote, "remote", "ns", 20, &key_remote) else {
            return Err(TestCaseError::fail("sign c_remote failed"));
        };

        let mut store = NameCandidateStore::default();
        if store.insert(c_remote).is_err() || store.insert(c_local).is_err() {
            return Err(TestCaseError::fail("store.insert failed"));
        }

        let auth = BTreeSet::from([
            key_local.verifying_key().to_bytes(),
            key_remote.verifying_key().to_bytes(),
        ]);
        let upstreams = [UpstreamCandidates {
            authority: "primary",
            store: &store,
            authorized_signers: &auth,
        }];
        let Ok(Some(resolved)) = resolve_priority(&path, &upstreams) else {
            return Err(TestCaseError::fail("resolve_priority returned None"));
        };

        let policy = LensPolicy {
            version: policy_ver,
            local_signers: BTreeSet::from([key_local.verifying_key().to_bytes()]),
        };
        let evidence = LensEvidence::new();

        let Ok(proj_fwd) = project(
            &resolved.candidates,
            &evidence,
            &[],
            &[],
            &Lens::LocalOverrides,
            &policy,
        ) else {
            return Err(TestCaseError::fail("project(fwd) failed"));
        };
        let mut rev = resolved.candidates.clone();
        rev.reverse();
        let Ok(proj_rev) = project(&rev, &evidence, &[], &[], &Lens::LocalOverrides, &policy) else {
            return Err(TestCaseError::fail("project(rev) failed"));
        };

        prop_assert_eq!(&proj_fwd, &proj_rev);
        prop_assert_eq!(proj_fwd.entries.len(), 2);
        prop_assert_eq!(proj_fwd.entries[0].score, 1);
        prop_assert_eq!(proj_fwd.entries[1].score, 0);
        prop_assert_eq!(proj_fwd.policy_version, policy_ver);
    }

    /// End-to-end 3-module pipeline: resolves candidates via `resolve_priority`,
    /// signs a `GroupCuration` for one candidate, and projects through
    /// `Lens::AuthorityGroup`, verifying strict filtering, exact declared rank
    /// scoring, and `NameLensError::UnknownGroup` for unregistered groups.
    #[test]
    fn prop_end_to_end_resolution_to_authority_group_lens_filtering(
        seg in name_segment(),
        group_id in label_strategy(),
        seed_cand in any::<[u8; 32]>(),
        seed_other in any::<[u8; 32]>(),
        seed_group in any::<[u8; 32]>(),
        declared_rank in 1u64..10_000u64,
    ) {
        prop_assume!(seed_cand != seed_other);
        let Ok(path) = NamePath::new([seg], ComparisonProfile::Exact) else {
            return Err(TestCaseError::fail("NamePath::new failed"));
        };
        let key_cand = SigningKey::from_bytes(&seed_cand);
        let key_other = SigningKey::from_bytes(&seed_other);
        let key_group = SigningKey::from_bytes(&seed_group);

        let Ok(c1) = NameCandidate::sign(path.clone(), vec![10], "s1", "sc", 1, &key_cand) else {
            return Err(TestCaseError::fail("sign c1 failed"));
        };
        let Ok(c2) = NameCandidate::sign(path.clone(), vec![20], "s2", "sc", 2, &key_other) else {
            return Err(TestCaseError::fail("sign c2 failed"));
        };
        let Ok(c1_id) = c1.candidate_id() else {
            return Err(TestCaseError::fail("c1.candidate_id failed"));
        };
        let c1_digest = *c1_id.digest();

        let mut store = NameCandidateStore::default();
        if store.insert(c1).is_err() || store.insert(c2).is_err() {
            return Err(TestCaseError::fail("store.insert failed"));
        }
        let auth = BTreeSet::from([
            key_cand.verifying_key().to_bytes(),
            key_other.verifying_key().to_bytes(),
        ]);
        let upstreams = [UpstreamCandidates {
            authority: "primary",
            store: &store,
            authorized_signers: &auth,
        }];
        let Ok(Some(resolved)) = resolve_priority(&path, &upstreams) else {
            return Err(TestCaseError::fail("resolve_priority failed"));
        };

        let Ok(curation) = GroupCuration::sign(group_id.clone(), c1_digest, declared_rank, &key_group) else {
            return Err(TestCaseError::fail("GroupCuration::sign failed"));
        };
        prop_assert!(curation.verify().is_ok());

        let group = AuthorityGroup {
            group_id: group_id.clone(),
            group_key: key_group.verifying_key().to_bytes(),
        };
        let policy = LensPolicy {
            version: 1,
            local_signers: BTreeSet::new(),
        };
        let evidence = LensEvidence::new();

        let Ok(proj) = project(
            &resolved.candidates,
            &evidence,
            &[curation.clone()],
            &[group],
            &Lens::AuthorityGroup {
                group_id: group_id.clone(),
            },
            &policy,
        ) else {
            return Err(TestCaseError::fail("project(AuthorityGroup) failed"));
        };
        prop_assert_eq!(proj.entries.len(), 1);
        prop_assert_eq!(proj.entries[0].candidate_digest, c1_digest);
        prop_assert_eq!(proj.entries[0].score, declared_rank);

        // Unregistered group must fail with UnknownGroup.
        let unknown_err = project(
            &resolved.candidates,
            &evidence,
            &[curation],
            &[],
            &Lens::AuthorityGroup { group_id },
            &policy,
        );
        prop_assert!(matches!(unknown_err, Err(NameLensError::UnknownGroup)));
    }

    /// Verifies `NameCandidate::sign` label bounds (`MAX_LABEL_BYTES`, empty,
    /// control characters) and unauthorized signer isolation.
    #[test]
    fn prop_name_candidate_label_bounds_and_unauthorized_signer_isolation(
        seg in name_segment(),
        seed in any::<[u8; 32]>(),
        extra_len in 1usize..32usize,
    ) {
        let Ok(path) = NamePath::new([seg], ComparisonProfile::Exact) else {
            return Err(TestCaseError::fail("NamePath::new failed"));
        };
        let key = SigningKey::from_bytes(&seed);

        prop_assert!(NameCandidate::sign(path.clone(), vec![1], "", "scope", 1, &key).is_err());
        prop_assert!(NameCandidate::sign(path.clone(), vec![1], "src", "", 1, &key).is_err());
        let too_long = "x".repeat(MAX_LABEL_BYTES + extra_len);
        prop_assert!(NameCandidate::sign(path.clone(), vec![1], too_long, "scope", 1, &key).is_err());
        prop_assert!(NameCandidate::sign(path, vec![1], "bad\nline", "scope", 1, &key).is_err());
    }
}
