//! Defensive offline-replay integration tests for `id_store::namespace_binding_resolution`.
//!
//! Covers unauthorized publisher filtering, cross-namespace replay rejection,
//! half-open lease expiry bounds, Exact vs. NFKC-casefold profile isolation,
//! deterministic collision visibility under priority resolution, and
//! one-vote-per-upstream anti-amplification under k-of-n quorum resolution.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn allowlist(keys: &[&SigningKey]) -> BTreeSet<[u8; 32]> {
    keys.iter()
        .map(|key| key.verifying_key().to_bytes())
        .collect()
}

fn make_signed_binding(
    namespace_id: LogicalGraphId,
    components: &[&str],
    comparison: BindingComparison,
    target: LogicalObjectId,
    lease_expires_at: u64,
    signer_id: &str,
    key: &SigningKey,
) -> OpenedNamespaceBinding {
    let path_components = components.iter().map(|part| (*part).to_owned()).collect();
    let binding = NamespaceBinding::new(
        namespace_id,
        path_components,
        comparison,
        target,
        BindingMode::FollowCurrent,
        None,
        lease_expires_at,
        None,
    )
    .expect("valid namespace binding should construct");
    binding
        .sign(signer_id, key)
        .expect("valid namespace binding should sign")
}

fn make_query(components: &[&str], profile: ComparisonProfile) -> NamePath {
    let owned: Vec<String> = components.iter().map(|part| (*part).to_owned()).collect();
    NamePath::new(owned, profile).expect("valid query path should construct")
}

#[test]
fn offline_replay_unauthorized_publisher_and_wrong_namespace_are_filtered_out() {
    let target_ns = LogicalGraphId::new([0x10u8; 32]);
    let foreign_ns = LogicalGraphId::new([0x20u8; 32]);
    let target_obj = LogicalObjectId::new([0xAAu8; 32]);

    let authorized_key = signing_key(0x01);
    let rogue_key = signing_key(0x02);
    let backup_key = signing_key(0x03);

    // Upstream A contains a validly signed binding from an unauthorized key and
    // a cross-namespace binding from an authorized key. Both must be skipped.
    let unauthorized_binding = make_signed_binding(
        target_ns,
        &["team", "handbook"],
        BindingComparison::Exact,
        LogicalObjectId::new([0xBBu8; 32]),
        5_000,
        "rogue-pub",
        &rogue_key,
    );
    let foreign_ns_binding = make_signed_binding(
        foreign_ns,
        &["team", "handbook"],
        BindingComparison::Exact,
        LogicalObjectId::new([0xCCu8; 32]),
        5_000,
        "auth-pub",
        &authorized_key,
    );
    let valid_backup = make_signed_binding(
        target_ns,
        &["team", "handbook"],
        BindingComparison::Exact,
        target_obj,
        5_000,
        "backup-pub",
        &backup_key,
    );

    let auth_a = allowlist(&[&authorized_key]);
    let auth_b = allowlist(&[&backup_key]);
    let bindings_a = [unauthorized_binding, foreign_ns_binding];
    let bindings_b = [valid_backup.clone()];

    let upstreams = [
        BindingUpstream {
            authority: "upstream-a",
            bindings: &bindings_a,
            authorized_publishers: &auth_a,
        },
        BindingUpstream {
            authority: "upstream-b",
            bindings: &bindings_b,
            authorized_publishers: &auth_b,
        },
    ];

    let query = make_query(&["team", "handbook"], ComparisonProfile::Exact);
    let matched = resolve_priority_bindings(&target_ns, &query, 1_000, &upstreams)
        .expect("resolution should succeed")
        .expect("upstream-b should match after upstream-a is filtered");

    assert_eq!(matched.authority, "upstream-b");
    assert_eq!(matched.candidates, vec![valid_backup]);
}

#[test]
fn offline_replay_lease_expiry_boundary_is_strictly_half_open() {
    let ns = LogicalGraphId::new([0x11u8; 32]);
    let key = signing_key(0x12);
    let auth = allowlist(&[&key]);

    let expiring = make_signed_binding(
        ns,
        &["docs", "policy"],
        BindingComparison::Exact,
        LogicalObjectId::new([0xD1u8; 32]),
        2_000,
        "pub-1",
        &key,
    );
    let bindings = [expiring.clone()];
    let upstreams = [BindingUpstream {
        authority: "primary",
        bindings: &bindings,
        authorized_publishers: &auth,
    }];
    let query = make_query(&["docs", "policy"], ComparisonProfile::Exact);

    // Strictly live at now = lease_expires_at - 1.
    let live = resolve_priority_bindings(&ns, &query, 1_999, &upstreams)
        .expect("resolution at 1999 should succeed")
        .expect("binding must be live before expiry");
    assert_eq!(live.candidates, vec![expiring]);

    // Expired at exact boundary now == lease_expires_at and beyond.
    assert!(
        resolve_priority_bindings(&ns, &query, 2_000, &upstreams)
            .expect("resolution at 2000 should succeed")
            .is_none()
    );
    assert!(
        resolve_priority_bindings(&ns, &query, 2_001, &upstreams)
            .expect("resolution at 2001 should succeed")
            .is_none()
    );
}

#[test]
fn offline_replay_comparison_profile_isolation_blocks_exact_vs_nfkc_cross_match() {
    let ns = LogicalGraphId::new([0x22u8; 32]);
    let key = signing_key(0x23);
    let auth = allowlist(&[&key]);

    let exact_binding = make_signed_binding(
        ns,
        &["docs", "index"],
        BindingComparison::Exact,
        LogicalObjectId::new([0xE1u8; 32]),
        5_000,
        "pub-exact",
        &key,
    );
    let nfkc_binding = make_signed_binding(
        ns,
        &["docs", "guide"],
        BindingComparison::NfkcCaseFold,
        LogicalObjectId::new([0xE2u8; 32]),
        5_000,
        "pub-nfkc",
        &key,
    );
    let bindings = [exact_binding, nfkc_binding.clone()];
    let upstreams = [BindingUpstream {
        authority: "single",
        bindings: &bindings,
        authorized_publishers: &auth,
    }];

    // Exact binding must not satisfy an NfkcCaseFold query.
    let nfkc_for_exact = make_query(&["docs", "index"], ComparisonProfile::NfkcCaseFold);
    assert!(
        resolve_priority_bindings(&ns, &nfkc_for_exact, 1_000, &upstreams)
            .expect("cross-profile query should succeed with None")
            .is_none()
    );

    // NfkcCaseFold binding must not satisfy an Exact query even with identical casing.
    let exact_for_nfkc = make_query(&["docs", "guide"], ComparisonProfile::Exact);
    assert!(
        resolve_priority_bindings(&ns, &exact_for_nfkc, 1_000, &upstreams)
            .expect("cross-profile query should succeed with None")
            .is_none()
    );

    // Matching NfkcCaseFold profile resolves case-folded query cleanly.
    let matching_nfkc = make_query(&["DOCS", "Guide"], ComparisonProfile::NfkcCaseFold);
    let matched = resolve_priority_bindings(&ns, &matching_nfkc, 1_000, &upstreams)
        .expect("matching NFKC query should succeed")
        .expect("NFKC binding should match case-folded query");
    assert_eq!(matched.candidates, vec![nfkc_binding]);
}

#[test]
fn offline_replay_priority_preserves_all_collisions_sorted_deterministically() {
    let ns = LogicalGraphId::new([0x33u8; 32]);
    let key = signing_key(0x34);
    let auth = allowlist(&[&key]);

    let first = make_signed_binding(
        ns,
        &["shared", "alias"],
        BindingComparison::Exact,
        LogicalObjectId::new([0x01u8; 32]),
        5_000,
        "pub-a",
        &key,
    );
    let second = make_signed_binding(
        ns,
        &["shared", "alias"],
        BindingComparison::Exact,
        LogicalObjectId::new([0x02u8; 32]),
        5_000,
        "pub-b",
        &key,
    );

    let forward_bindings = [first.clone(), second.clone()];
    let reverse_bindings = [second, first];
    let query = make_query(&["shared", "alias"], ComparisonProfile::Exact);

    let res_fwd = resolve_priority_bindings(
        &ns,
        &query,
        1_000,
        &[BindingUpstream {
            authority: "upstream-0",
            bindings: &forward_bindings,
            authorized_publishers: &auth,
        }],
    )
    .expect("forward resolution should succeed")
    .expect("collision set should be returned");

    let res_rev = resolve_priority_bindings(
        &ns,
        &query,
        1_000,
        &[BindingUpstream {
            authority: "upstream-0",
            bindings: &reverse_bindings,
            authorized_publishers: &auth,
        }],
    )
    .expect("reverse resolution should succeed")
    .expect("collision set should be returned");

    assert_eq!(res_fwd.candidates.len(), 2);
    assert_eq!(res_fwd.candidates, res_rev.candidates);
    assert!(
        res_fwd.candidates[0].id().content_id().digest()
            < res_fwd.candidates[1].id().content_id().digest()
    );
}

#[test]
fn offline_replay_quorum_enforces_one_vote_per_upstream_and_rejects_oversized_k() {
    let ns = LogicalGraphId::new([0x44u8; 32]);
    let key_a = signing_key(0x41);
    let key_b = signing_key(0x42);
    let auth_a = allowlist(&[&key_a]);
    let auth_b = allowlist(&[&key_b]);

    let target_a = LogicalObjectId::new([0xF1u8; 32]);
    let target_b = LogicalObjectId::new([0xF2u8; 32]);

    // Upstream A submits two distinct signed bindings for target_a.
    // Under k=2 quorum, Upstream A must still count as only 1 vote.
    let dup_a1 = make_signed_binding(
        ns,
        &["release", "stable"],
        BindingComparison::Exact,
        target_a,
        5_000,
        "pub-a-1",
        &key_a,
    );
    let dup_a2 = make_signed_binding(
        ns,
        &["release", "stable"],
        BindingComparison::Exact,
        target_a,
        6_000,
        "pub-a-2",
        &key_a,
    );
    let dissent_b = make_signed_binding(
        ns,
        &["release", "stable"],
        BindingComparison::Exact,
        target_b,
        5_000,
        "pub-b",
        &key_b,
    );

    let query = make_query(&["release", "stable"], ComparisonProfile::Exact);
    let bindings_a = [dup_a1, dup_a2];
    let bindings_b_dissent = [dissent_b];

    let upstreams_split = [
        BindingUpstream {
            authority: "upstream-a",
            bindings: &bindings_a,
            authorized_publishers: &auth_a,
        },
        BindingUpstream {
            authority: "upstream-b",
            bindings: &bindings_b_dissent,
            authorized_publishers: &auth_b,
        },
    ];

    // k > upstreams.len() must fail closed with NameCandidateError::Invalid.
    let policy_too_large = QuorumPolicy::new(3).expect("k=3 policy should construct");
    assert!(matches!(
        resolve_quorum_bindings(&ns, &query, 1_000, &upstreams_split, policy_too_large),
        Err(NameCandidateError::Invalid(_))
    ));

    // Duplicate bindings from one upstream cannot self-satisfy k=2 quorum.
    let policy_two = QuorumPolicy::new(2).expect("k=2 policy should construct");
    assert!(
        resolve_quorum_bindings(&ns, &query, 1_000, &upstreams_split, policy_two)
            .expect("split quorum resolution should succeed")
            .is_none()
    );

    // Once upstream-b agrees on target_a, quorum succeeds with both authorities.
    let agree_b = make_signed_binding(
        ns,
        &["release", "stable"],
        BindingComparison::Exact,
        target_a,
        5_000,
        "pub-b-agree",
        &key_b,
    );
    let bindings_b_agree = [agree_b];
    let upstreams_agree = [
        BindingUpstream {
            authority: "upstream-a",
            bindings: &bindings_a,
            authorized_publishers: &auth_a,
        },
        BindingUpstream {
            authority: "upstream-b",
            bindings: &bindings_b_agree,
            authorized_publishers: &auth_b,
        },
    ];

    let quorum = resolve_quorum_bindings(&ns, &query, 1_000, &upstreams_agree, policy_two)
        .expect("agreeing quorum resolution should succeed")
        .expect("two agreeing upstreams must satisfy k=2 quorum");
    assert_eq!(quorum.target, target_a);
    assert_eq!(
        quorum.agreeing_authorities,
        vec!["upstream-a".to_owned(), "upstream-b".to_owned()]
    );
    assert_eq!(quorum.candidates.len(), 3);
}
