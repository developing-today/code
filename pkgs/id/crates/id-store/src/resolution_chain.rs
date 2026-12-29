//! Deterministic composition of signed name candidates from ordered upstreams.
//!
//! This is the policy seam for the generalized namespace resolver. The
//! priority policy queries each configured upstream in order, returns every
//! authorized match from the first upstream that has any, and does not
//! silently choose between collisions inside that upstream. The quorum
//! policy instead consults every upstream and trusts a target only once
//! k distinct upstreams agree on it. Lens projection and network graph
//! walks remain separate steps.

use std::collections::{BTreeMap, BTreeSet};

use crate::name_candidates::{NameCandidate, NameCandidateError, NameCandidateStore, NamePath};

/// One configured upstream and the signers authorized to assert names there.
pub struct UpstreamCandidates<'a> {
    /// Stable authority label used in the resolution explanation.
    pub authority: &'a str,
    /// Candidates discovered in this authority's namespace graph.
    pub store: &'a NameCandidateStore,
    /// Signers whose assertions are authorized by this authority.
    pub authorized_signers: &'a BTreeSet<[u8; 32]>,
}

/// One policy-ready candidate. Callers validate authorization/liveness and
/// sort each upstream's candidates by `order_key` before selection.
#[derive(Clone, Debug)]
pub(crate) struct PreparedResolutionCandidate<T> {
    pub(crate) target: Vec<u8>,
    pub(crate) order_key: Vec<u8>,
    pub(crate) value: T,
}

/// One upstream's already filtered, deterministically ordered candidate set.
#[derive(Clone, Debug)]
pub(crate) struct PreparedResolutionUpstream<T> {
    pub(crate) authority: String,
    pub(crate) candidates: Vec<PreparedResolutionCandidate<T>>,
}

/// Generic first-match selection result shared by namespace record types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PrioritySelection<T> {
    pub(crate) authority: String,
    pub(crate) candidates: Vec<T>,
}

/// Generic k-of-n selection result shared by namespace record types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct QuorumSelection<T> {
    pub(crate) target: Vec<u8>,
    pub(crate) agreeing_authorities: Vec<String>,
    pub(crate) candidates: Vec<T>,
}

/// All matching candidates from the first matching upstream in chain order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriorityMatch {
    /// The upstream whose candidates won by configured priority.
    pub authority: String,
    /// Every authorized candidate from that upstream, in stable candidate-ID order.
    /// Multiple entries are preserved for a later lens or disambiguation step.
    pub candidates: Vec<NameCandidate>,
}

/// Resolve `query` against an ordered first-match priority chain.
///
/// The order of `upstreams` is the user's explicit priority. An upstream with
/// no authorized candidates is skipped. The first upstream with one or more
/// matches wins, and all of its candidates are returned so collisions remain
/// visible. Later upstreams are not consulted after that point.
///
/// Oracle: for a fixed ordered input, the result is the complete match set
/// from the lowest-index upstream with at least one authorized candidate;
/// if no upstream has a match, the result is `None`.
pub fn resolve_priority(
    query: &NamePath,
    upstreams: &[UpstreamCandidates<'_>],
) -> Result<Option<PriorityMatch>, NameCandidateError> {
    let prepared = prepare_name_upstreams(query, upstreams)?;
    Ok(select_priority(&prepared).map(|selected| PriorityMatch {
        authority: selected.authority,
        candidates: selected.candidates,
    }))
}

/// An explicit k-of-n quorum policy for namespace resolution.
///
/// Where the priority policy trusts the first upstream that answers, a
/// quorum policy trusts a target only once `required` distinct configured
/// upstreams agree on it. The two policies are independent: configuring a
/// quorum never changes what [`resolve_priority`] returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuorumPolicy {
    /// How many distinct upstreams must assert the same target.
    required: usize,
}

impl QuorumPolicy {
    /// Build a policy requiring agreement from `required` distinct upstreams.
    ///
    /// `required` must be at least one; whether it exceeds the number of
    /// configured upstreams can only be judged at resolution time, where it
    /// is rejected by [`resolve_quorum`].
    pub fn new(required: usize) -> Result<Self, NameCandidateError> {
        if required == 0 {
            return Err(NameCandidateError::Invalid(
                "quorum must require at least one upstream",
            ));
        }
        Ok(Self { required })
    }

    /// How many distinct upstreams must assert the same target.
    #[must_use]
    pub const fn required(&self) -> usize {
        self.required
    }
}

/// A target asserted by enough distinct upstreams to meet a quorum policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuorumMatch {
    /// The target bytes the agreeing upstreams assert.
    pub target: Vec<u8>,
    /// Labels of the agreeing upstreams, in chain order. Only upstreams
    /// that assert `target` appear; disagreeing upstreams are not listed.
    pub agreeing_authorities: Vec<String>,
    /// Every authorized candidate asserting `target` from an agreeing
    /// upstream, ordered by upstream chain order and, within one upstream,
    /// by candidate ID. Collisions inside an agreeing upstream remain
    /// visible, exactly as in the priority policy.
    pub candidates: Vec<NameCandidate>,
}

/// Select the first non-empty upstream from pre-filtered candidates. Candidate
/// order keys define a deterministic order within each upstream; collisions
/// are deliberately retained.
pub(crate) fn select_priority<T: Clone>(
    upstreams: &[PreparedResolutionUpstream<T>],
) -> Option<PrioritySelection<T>> {
    let upstream = upstreams
        .iter()
        .find(|upstream| !upstream.candidates.is_empty())?;
    let mut candidates = upstream.candidates.iter().collect::<Vec<_>>();
    candidates.sort_by(|left, right| left.order_key.cmp(&right.order_key));
    Some(PrioritySelection {
        authority: upstream.authority.clone(),
        candidates: candidates
            .into_iter()
            .map(|candidate| candidate.value.clone())
            .collect(),
    })
}

/// Select a k-of-n target from pre-filtered candidates. Agreement is counted
/// once per upstream, while every matching candidate from agreeing upstreams
/// is retained in deterministic order.
pub(crate) fn select_quorum<T: Clone>(
    upstreams: &[PreparedResolutionUpstream<T>],
    required: usize,
) -> Option<QuorumSelection<T>> {
    let mut groups: BTreeMap<Vec<u8>, BTreeMap<usize, Vec<&PreparedResolutionCandidate<T>>>> =
        BTreeMap::new();
    for (index, upstream) in upstreams.iter().enumerate() {
        for candidate in &upstream.candidates {
            groups
                .entry(candidate.target.clone())
                .or_default()
                .entry(index)
                .or_default()
                .push(candidate);
        }
    }
    let winner = groups
        .into_iter()
        .filter(|(_, by_upstream)| by_upstream.len() >= required)
        .min_by(|(left_target, left), (right_target, right)| {
            left.keys()
                .next()
                .cmp(&right.keys().next())
                .then_with(|| left_target.cmp(right_target))
        })?;
    let (target, by_upstream) = winner;
    let mut agreeing_authorities = Vec::with_capacity(by_upstream.len());
    let mut candidates = Vec::new();
    for (index, mut upstream_candidates) in by_upstream {
        agreeing_authorities.push(upstreams[index].authority.clone());
        upstream_candidates.sort_by(|left, right| left.order_key.cmp(&right.order_key));
        candidates.extend(
            upstream_candidates
                .into_iter()
                .map(|candidate| candidate.value.clone()),
        );
    }
    Some(QuorumSelection {
        target,
        agreeing_authorities,
        candidates,
    })
}

/// Prepare the existing name-candidate API for the shared selectors.
fn prepare_name_upstreams(
    query: &NamePath,
    upstreams: &[UpstreamCandidates<'_>],
) -> Result<Vec<PreparedResolutionUpstream<NameCandidate>>, NameCandidateError> {
    upstreams
        .iter()
        .map(|upstream| {
            let candidates = upstream
                .store
                .query(query, upstream.authorized_signers)?
                .into_iter()
                .map(|value| {
                    Ok(PreparedResolutionCandidate {
                        target: value.target().to_vec(),
                        order_key: value.candidate_id()?.digest().to_vec(),
                        value,
                    })
                })
                .collect::<Result<Vec<_>, NameCandidateError>>()?;
            Ok(PreparedResolutionUpstream {
                authority: upstream.authority.to_owned(),
                candidates,
            })
        })
        .collect()
}

/// Resolve `query` against a k-of-n quorum chain.
///
/// Every configured upstream is consulted. A target reaches quorum when at
/// least `policy.required()` distinct upstreams each return one or more
/// authorized candidates asserting that exact target; multiple candidates
/// from a single upstream still count as one upstream's agreement. If
/// several targets reach quorum, the winner is the one whose earliest
/// agreeing upstream comes first in chain order, with target bytes as the
/// final tie-break, so the result is fully deterministic for a fixed input.
///
/// Oracle: for a fixed input, group every authorized candidate by target;
/// a group qualifies when the number of distinct upstreams contributing to
/// it is at least k; the result is the qualifying group selected by
/// (earliest contributing upstream index, target bytes), or `None` when no
/// group qualifies.
pub fn resolve_quorum(
    query: &NamePath,
    upstreams: &[UpstreamCandidates<'_>],
    policy: QuorumPolicy,
) -> Result<Option<QuorumMatch>, NameCandidateError> {
    if policy.required() > upstreams.len() {
        return Err(NameCandidateError::Invalid(
            "quorum requires more upstreams than are configured",
        ));
    }
    let prepared = prepare_name_upstreams(query, upstreams)?;
    Ok(
        select_quorum(&prepared, policy.required()).map(|selected| QuorumMatch {
            target: selected.target,
            agreeing_authorities: selected.agreeing_authorities,
            candidates: selected.candidates,
        }),
    )
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use ed25519_dalek::SigningKey;
    use proptest::prop_assert_eq;

    use super::{QuorumPolicy, UpstreamCandidates, resolve_priority, resolve_quorum};
    use crate::name_candidates::{ComparisonProfile, NameCandidate, NameCandidateStore, NamePath};

    #[expect(clippy::unwrap_used)]
    fn candidate(name: &str, target: &[u8], source: &str, seed: u8) -> NameCandidate {
        let signer = SigningKey::from_bytes(&[seed; 32]);
        NameCandidate::sign(
            NamePath::new([name], ComparisonProfile::Exact).unwrap(),
            target.to_vec(),
            source,
            "worlds",
            1,
            &signer,
        )
        .unwrap()
    }

    fn authorized(seed: u8) -> BTreeSet<[u8; 32]> {
        BTreeSet::from([SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes()])
    }

    #[test]
    #[expect(clippy::unwrap_used)]
    fn priority_skips_misses_and_returns_all_collisions_from_first_match() {
        let query = NamePath::new(["chess"], ComparisonProfile::Exact).unwrap();
        let mut first = NameCandidateStore::default();
        first
            .insert(candidate("chess", b"target-a", "guild", 1))
            .unwrap();
        first
            .insert(candidate("chess", b"target-b", "guild", 2))
            .unwrap();
        let mut second = NameCandidateStore::default();
        second
            .insert(candidate("chess", b"target-c", "public", 3))
            .unwrap();
        let empty = NameCandidateStore::default();
        let first_signers = BTreeSet::from([
            SigningKey::from_bytes(&[1; 32]).verifying_key().to_bytes(),
            SigningKey::from_bytes(&[2; 32]).verifying_key().to_bytes(),
        ]);
        let second_signers = authorized(3);
        let no_signers = BTreeSet::new();

        let result = resolve_priority(
            &query,
            &[
                UpstreamCandidates {
                    authority: "unavailable",
                    store: &empty,
                    authorized_signers: &no_signers,
                },
                UpstreamCandidates {
                    authority: "friends",
                    store: &first,
                    authorized_signers: &first_signers,
                },
                UpstreamCandidates {
                    authority: "public",
                    store: &second,
                    authorized_signers: &second_signers,
                },
            ],
        )
        .unwrap()
        .unwrap();

        assert_eq!(result.authority, "friends");
        assert_eq!(result.candidates.len(), 2);
        assert!(
            result
                .candidates
                .iter()
                .any(|item| item.target() == b"target-a")
        );
        assert!(
            result
                .candidates
                .iter()
                .any(|item| item.target() == b"target-b")
        );
    }

    #[test]
    #[expect(clippy::unwrap_used)]
    fn priority_returns_none_when_every_upstream_misses() {
        let query = NamePath::new(["chess"], ComparisonProfile::Exact).unwrap();
        let store = NameCandidateStore::default();
        let signers = BTreeSet::new();

        let result = resolve_priority(
            &query,
            &[UpstreamCandidates {
                authority: "friends",
                store: &store,
                authorized_signers: &signers,
            }],
        )
        .unwrap();

        assert!(result.is_none());
    }

    #[expect(clippy::unwrap_used)]
    fn store_with(entries: &[(&str, &[u8], &str, u8)]) -> NameCandidateStore {
        let mut store = NameCandidateStore::default();
        for (name, target, source, seed) in entries {
            store
                .insert(candidate(name, target, source, *seed))
                .unwrap();
        }
        store
    }

    #[test]
    #[expect(clippy::unwrap_used)]
    fn quorum_reached_when_k_distinct_upstreams_agree() {
        // Oracle: target-a is asserted by two distinct upstreams (friends,
        // guild) and target-b by one (public); with k = 2 exactly the
        // target-a group qualifies.
        let query = NamePath::new(["chess"], ComparisonProfile::Exact).unwrap();
        let friends = store_with(&[("chess", b"target-a", "guild", 1)]);
        let guild = store_with(&[("chess", b"target-a", "guild", 2)]);
        let public = store_with(&[("chess", b"target-b", "public", 3)]);
        let signers1 = authorized(1);
        let signers2 = authorized(2);
        let signers3 = authorized(3);

        let result = resolve_quorum(
            &query,
            &[
                UpstreamCandidates {
                    authority: "friends",
                    store: &friends,
                    authorized_signers: &signers1,
                },
                UpstreamCandidates {
                    authority: "guild",
                    store: &guild,
                    authorized_signers: &signers2,
                },
                UpstreamCandidates {
                    authority: "public",
                    store: &public,
                    authorized_signers: &signers3,
                },
            ],
            QuorumPolicy::new(2).unwrap(),
        )
        .unwrap()
        .unwrap();

        assert_eq!(result.target, b"target-a".to_vec());
        assert_eq!(result.agreeing_authorities, ["friends", "guild"]);
        assert_eq!(result.candidates.len(), 2);
        assert!(
            result
                .candidates
                .iter()
                .all(|item| item.target() == b"target-a")
        );
    }

    #[test]
    #[expect(clippy::unwrap_used)]
    fn quorum_not_reached_when_upstreams_disagree() {
        // Oracle: each target is asserted by exactly one upstream, so no
        // group reaches k = 2 and the result is None.
        let query = NamePath::new(["chess"], ComparisonProfile::Exact).unwrap();
        let friends = store_with(&[("chess", b"target-a", "guild", 1)]);
        let public = store_with(&[("chess", b"target-b", "public", 2)]);
        let signers1 = authorized(1);
        let signers2 = authorized(2);

        let result = resolve_quorum(
            &query,
            &[
                UpstreamCandidates {
                    authority: "friends",
                    store: &friends,
                    authorized_signers: &signers1,
                },
                UpstreamCandidates {
                    authority: "public",
                    store: &public,
                    authorized_signers: &signers2,
                },
            ],
            QuorumPolicy::new(2).unwrap(),
        )
        .unwrap();

        assert!(result.is_none());
    }

    #[test]
    #[expect(clippy::unwrap_used)]
    fn quorum_counts_distinct_upstreams_not_candidates() {
        // Oracle: one upstream asserting a target twice is one agreement,
        // so k = 2 is not reached even though two candidates match and a
        // second upstream is configured (it simply does not assert the
        // target).
        let query = NamePath::new(["chess"], ComparisonProfile::Exact).unwrap();
        let friends = store_with(&[
            ("chess", b"target-a", "guild", 1),
            ("chess", b"target-a", "guild", 2),
        ]);
        let empty = NameCandidateStore::default();
        let signers = BTreeSet::from([
            SigningKey::from_bytes(&[1; 32]).verifying_key().to_bytes(),
            SigningKey::from_bytes(&[2; 32]).verifying_key().to_bytes(),
        ]);
        let no_signers = BTreeSet::new();

        let result = resolve_quorum(
            &query,
            &[
                UpstreamCandidates {
                    authority: "friends",
                    store: &friends,
                    authorized_signers: &signers,
                },
                UpstreamCandidates {
                    authority: "unavailable",
                    store: &empty,
                    authorized_signers: &no_signers,
                },
            ],
            QuorumPolicy::new(2).unwrap(),
        )
        .unwrap();

        assert!(result.is_none());
    }

    #[test]
    #[expect(clippy::unwrap_used)]
    fn quorum_rejects_zero_and_oversized_requirements() {
        // Oracle: k = 0 is not a policy, and a k larger than the configured
        // chain can never be met, so both are contract errors, not misses.
        let query = NamePath::new(["chess"], ComparisonProfile::Exact).unwrap();
        let store = NameCandidateStore::default();
        let signers = BTreeSet::new();

        assert!(QuorumPolicy::new(0).is_err());
        let result = resolve_quorum(
            &query,
            &[UpstreamCandidates {
                authority: "friends",
                store: &store,
                authorized_signers: &signers,
            }],
            QuorumPolicy::new(2).unwrap(),
        );
        assert!(result.is_err());
    }

    proptest::proptest! {
        #[test]
        #[expect(clippy::unwrap_used)]
        fn quorum_matches_the_distinct_upstream_count_model(
            hits in proptest::collection::vec(proptest::bool::ANY, 1..6),
            required in 1usize..4,
        ) {
            // Oracle: a straightforward model counts the distinct upstreams
            // asserting the single target; quorum is reached exactly when
            // that count is at least k, and the agreeing authorities are
            // precisely the hitting upstreams in chain order.
            let query = NamePath::new(["chess"], ComparisonProfile::Exact).unwrap();
            let stores = hits
                .iter()
                .enumerate()
                .map(|(index, hit)| {
                    let mut store = NameCandidateStore::default();
                    if *hit {
                        store
                            .insert(candidate("chess", b"target-a", "upstream", index as u8 + 1))
                            .unwrap();
                    }
                    store
                })
                .collect::<Vec<_>>();
            let signers = (0..hits.len())
                .map(|index| authorized(index as u8 + 1))
                .collect::<Vec<_>>();
            let authorities = (0..hits.len())
                .map(|index| format!("upstream-{index}"))
                .collect::<Vec<_>>();
            let upstreams = stores
                .iter()
                .zip(&signers)
                .zip(&authorities)
                .map(|((store, authorized_signers), authority)| UpstreamCandidates {
                    authority,
                    store,
                    authorized_signers,
                })
                .collect::<Vec<_>>();

            let expected_authorities: Vec<&str> = hits
                .iter()
                .enumerate()
                .filter(|(_, hit)| **hit)
                .map(|(index, _)| authorities[index].as_str())
                .collect();
            if required > hits.len() {
                // Oracle: a quorum larger than the chain is a contract error.
                assert!(
                    resolve_quorum(&query, &upstreams, QuorumPolicy::new(required).unwrap())
                        .is_err()
                );
            } else {
                let result =
                    resolve_quorum(&query, &upstreams, QuorumPolicy::new(required).unwrap())
                        .unwrap();
                if expected_authorities.len() >= required {
                    let matched = result.unwrap();
                    prop_assert_eq!(matched.target, b"target-a".to_vec());
                    prop_assert_eq!(
                        matched
                            .agreeing_authorities
                            .iter()
                            .map(String::as_str)
                            .collect::<Vec<_>>(),
                        expected_authorities,
                    );
                } else {
                    prop_assert_eq!(result, None);
                }
            }
        }
    }

    proptest::proptest! {
        #[test]
        #[expect(clippy::unwrap_used)]
        fn selection_matches_the_first_nonempty_upstream_model(hits in proptest::collection::vec(proptest::bool::ANY, 0..8)) {
            // Oracle: a straightforward model scan over the configured hit/miss
            // sequence returns exactly its first true index, or no result.
            let query = NamePath::new(["chess"], ComparisonProfile::Exact).unwrap();
            let stores = hits
                .iter()
                .enumerate()
                .map(|(index, hit)| {
                    let mut store = NameCandidateStore::default();
                    if *hit {
                        store
                            .insert(candidate("chess", format!("target-{index}").as_bytes(), "upstream", index as u8 + 1))
                            .unwrap();
                    }
                    store
                })
                .collect::<Vec<_>>();
            let signers = (0..hits.len())
                .map(|index| authorized(index as u8 + 1))
                .collect::<Vec<_>>();
            let authorities = (0..hits.len())
                .map(|index| format!("upstream-{index}"))
                .collect::<Vec<_>>();
            let upstreams = stores
                .iter()
                .zip(&signers)
                .zip(&authorities)
                .map(|((store, authorized_signers), authority)| UpstreamCandidates {
                    authority,
                    store,
                    authorized_signers,
                })
                .collect::<Vec<_>>();

            let result = resolve_priority(&query, &upstreams).unwrap();
            let expected = hits.iter().position(|hit| *hit);
            prop_assert_eq!(
                result.as_ref().map(|matched| matched.authority.as_str()),
                expected.map(|index| authorities[index].as_str()),
            );
            prop_assert_eq!(
                result.as_ref().map(|matched| matched.candidates.len()),
                expected.map(|_| 1),
            );
        }
    }
}
