//! Deterministic composition of signed name candidates from ordered upstreams.
//!
//! This is the priority-policy seam for the generalized namespace resolver:
//! query each configured upstream in order, return every authorized match
//! from the first upstream that has any, and do not silently choose between
//! collisions inside that upstream. Lens projection and network graph walks
//! remain separate steps.

use std::collections::BTreeSet;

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
    for upstream in upstreams {
        let candidates = upstream.store.query(query, upstream.authorized_signers)?;
        if !candidates.is_empty() {
            return Ok(Some(PriorityMatch {
                authority: upstream.authority.to_owned(),
                candidates,
            }));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use ed25519_dalek::SigningKey;
    use proptest::prop_assert_eq;

    use super::{UpstreamCandidates, resolve_priority};
    use crate::name_candidates::{ComparisonProfile, NameCandidate, NameCandidateStore, NamePath};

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

    proptest::proptest! {
        #[test]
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
