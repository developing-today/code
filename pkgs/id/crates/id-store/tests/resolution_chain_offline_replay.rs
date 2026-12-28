//! Offline-replay verification tests for `id_store::resolution_chain`.
//!
//! Covers priority first-match collision preservation, unauthorized-signer
//! exclusion, k-of-n quorum distinct-upstream counting, zero/over-subscribed
//! quorum rejection, and deterministic tie-breaking without network or I/O.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{
    ComparisonProfile, NameCandidate, NameCandidateError, NameCandidateStore, NamePath,
};
use id_store::resolution_chain::{
    QuorumPolicy, UpstreamCandidates, resolve_priority, resolve_quorum,
};

fn signer_pubkey(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn authorized(seeds: &[u8]) -> BTreeSet<[u8; 32]> {
    seeds.iter().map(|&seed| signer_pubkey(seed)).collect()
}

fn signed_candidate(
    name: &str,
    target: &[u8],
    source: &str,
    seed: u8,
) -> Result<NameCandidate, NameCandidateError> {
    let signer = SigningKey::from_bytes(&[seed; 32]);
    let path = NamePath::new([name], ComparisonProfile::Exact)?;
    NameCandidate::sign(path, target.to_vec(), source, "worlds", 1, &signer)
}

#[test]
fn offline_replay_priority_skips_unauthorized_and_preserves_first_upstream_collisions() {
    let query = NamePath::new(["atlas"], ComparisonProfile::Exact);
    assert!(query.is_ok());
    if let Ok(query) = query {
        let mut upstream_zero = NameCandidateStore::default();
        if let Ok(c) = signed_candidate("atlas", b"untrusted-target", "edge", 9) {
            assert!(upstream_zero.insert(c).is_ok());
        }
        let mut upstream_one = NameCandidateStore::default();
        if let Ok(c1) = signed_candidate("atlas", b"target-alpha", "guild", 1) {
            assert!(upstream_one.insert(c1).is_ok());
        }
        if let Ok(c2) = signed_candidate("atlas", b"target-beta", "guild", 2) {
            assert!(upstream_one.insert(c2).is_ok());
        }
        let mut upstream_two = NameCandidateStore::default();
        if let Ok(c3) = signed_candidate("atlas", b"target-gamma", "public", 3) {
            assert!(upstream_two.insert(c3).is_ok());
        }

        let auth_zero = authorized(&[10]); // does NOT authorize seed 9
        let auth_one = authorized(&[1, 2]);
        let auth_two = authorized(&[3]);

        let resolved = resolve_priority(
            &query,
            &[
                UpstreamCandidates {
                    authority: "untrusted-edge",
                    store: &upstream_zero,
                    authorized_signers: &auth_zero,
                },
                UpstreamCandidates {
                    authority: "guild",
                    store: &upstream_one,
                    authorized_signers: &auth_one,
                },
                UpstreamCandidates {
                    authority: "public",
                    store: &upstream_two,
                    authorized_signers: &auth_two,
                },
            ],
        );
        assert!(resolved.is_ok());
        if let Ok(Some(matched)) = resolved {
            assert_eq!(matched.authority, "guild");
            assert_eq!(matched.candidates.len(), 2);
            let targets: BTreeSet<&[u8]> = matched
                .candidates
                .iter()
                .map(NameCandidate::target)
                .collect();
            assert!(targets.contains(&b"target-alpha"[..]));
            assert!(targets.contains(&b"target-beta"[..]));
            assert!(!targets.contains(&b"target-gamma"[..]));
        } else {
            assert!(false, "expected priority match from guild");
        }
    }
}

#[test]
fn offline_replay_quorum_rejects_zero_and_oversubscribed_thresholds() {
    assert!(QuorumPolicy::new(0).is_err());

    let query = NamePath::new(["atlas"], ComparisonProfile::Exact);
    let policy = QuorumPolicy::new(3);
    assert!(query.is_ok() && policy.is_ok());
    if let (Ok(query), Ok(policy)) = (query, policy) {
        let store = NameCandidateStore::default();
        let signers = BTreeSet::new();
        let upstreams = [
            UpstreamCandidates {
                authority: "a",
                store: &store,
                authorized_signers: &signers,
            },
            UpstreamCandidates {
                authority: "b",
                store: &store,
                authorized_signers: &signers,
            },
        ];
        let err = resolve_quorum(&query, &upstreams, policy);
        assert!(matches!(err, Err(NameCandidateError::Invalid(_))));
    }
}

#[test]
fn offline_replay_quorum_counts_one_vote_per_upstream_not_per_candidate() {
    let query = NamePath::new(["relay"], ComparisonProfile::Exact);
    let policy = QuorumPolicy::new(2);
    assert!(query.is_ok() && policy.is_ok());
    if let (Ok(query), Ok(policy)) = (query, policy) {
        // Two distinct authorized signers inside the SAME upstream still count as 1 upstream.
        let mut single_upstream = NameCandidateStore::default();
        if let Ok(c1) = signed_candidate("relay", b"shared-target", "alpha", 1) {
            assert!(single_upstream.insert(c1).is_ok());
        }
        if let Ok(c2) = signed_candidate("relay", b"shared-target", "alpha", 2) {
            assert!(single_upstream.insert(c2).is_ok());
        }
        let empty = NameCandidateStore::default();
        let auth_both = authorized(&[1, 2]);
        let auth_none = BTreeSet::new();

        let res = resolve_quorum(
            &query,
            &[
                UpstreamCandidates {
                    authority: "alpha",
                    store: &single_upstream,
                    authorized_signers: &auth_both,
                },
                UpstreamCandidates {
                    authority: "beta",
                    store: &empty,
                    authorized_signers: &auth_none,
                },
            ],
            policy,
        );
        assert_eq!(res, Ok(None));
    }
}

#[test]
fn offline_replay_quorum_selects_earliest_upstream_and_deterministic_target_tiebreak() {
    let query = NamePath::new(["node"], ComparisonProfile::Exact);
    let policy = QuorumPolicy::new(2);
    assert!(query.is_ok() && policy.is_ok());
    if let (Ok(query), Ok(policy)) = (query, policy) {
        // Upstreams 0 and 1 agree on both target-b and target-a; tie-break picks target-a.
        let mut u0 = NameCandidateStore::default();
        let mut u1 = NameCandidateStore::default();
        for (store, seed, label) in [(&mut u0, 11u8, "u0"), (&mut u1, 12u8, "u1")] {
            if let Ok(cb) = signed_candidate("node", b"target-b", label, seed) {
                assert!(store.insert(cb).is_ok());
            }
            if let Ok(ca) = signed_candidate("node", b"target-a", label, seed) {
                assert!(store.insert(ca).is_ok());
            }
        }
        let auth0 = authorized(&[11]);
        let auth1 = authorized(&[12]);

        let res = resolve_quorum(
            &query,
            &[
                UpstreamCandidates {
                    authority: "u0",
                    store: &u0,
                    authorized_signers: &auth0,
                },
                UpstreamCandidates {
                    authority: "u1",
                    store: &u1,
                    authorized_signers: &auth1,
                },
            ],
            policy,
        );
        assert!(res.is_ok());
        if let Ok(Some(matched)) = res {
            assert_eq!(matched.target, b"target-a".to_vec());
            assert_eq!(
                matched.agreeing_authorities,
                vec!["u0".to_owned(), "u1".to_owned()]
            );
            assert_eq!(matched.candidates.len(), 2);
        } else {
            assert!(false, "expected deterministic quorum winner target-a");
        }
    }
}
