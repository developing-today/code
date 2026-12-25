//! Cross-module property-based integration tests for `tags`, `tag_claims`,
//! `tag_index`, and `search`.
//!
//! Validates:
//! - Exact agreement between [`live_claims`] and [`compacted_claims`] across
//!   random causal DAGs of `tag.set` and `tag.clear` events under arbitrary
//!   arrival-order permutations, including observed-remove causality (a clear
//!   never removes a claim outside its causal past).
//! - Exact agreement between [`TagIndex`]-backed [`search::search`] /
//!   [`search::search_terms`] and an independent brute-force reference oracle,
//!   plus deterministic subject/claim ordering.
//! - [`LocalClaim::id_for`] domain separation and length-prefix collision
//!   resistance (`("a", Some("bc")) != ("ab", Some("c"))`, `Some("") != None`).
//! - Boundary enforcement in [`check_op`] (`MAX_NAME_BYTES`, `MAX_VALUE_BYTES`,
//!   `MAX_CLEAR_CLAIMS`) and panic-freedom of [`tags::parse_search_query`].

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet, HashMap};

use id_core::waiting::AuthorKey;
use id_store::search::{Hit, Term, ValueMatch, search, search_terms};
use id_store::tag_claims::{
    Applied, CLEAR_KIND, Claim, LocalClaim, MAX_CLEAR_CLAIMS, MAX_NAME_BYTES, MAX_VALUE_BYTES,
    SET_KIND, TagOp, TagScope, check_op, compacted_claims, live_claims,
};
use id_store::tag_index::TagIndex;
use id_store::tags::parse_search_query;
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_from(seed: u16) -> Hash {
    let mut bytes = [0u8; 32];
    bytes[0..2].copy_from_slice(&seed.to_be_bytes());
    Hash::from_bytes(bytes)
}

fn author_from(seed: u8) -> AuthorKey {
    [seed; 32]
}

fn reference_search_terms(
    claims: &[Claim],
    terms: &[Term<'_>],
    subject_kind: impl Fn(&Hash) -> Option<String>,
) -> Vec<Hit> {
    let mut by_subject: BTreeMap<[u8; 32], Vec<&Claim>> = BTreeMap::new();
    for c in claims {
        by_subject.entry(*c.subject.as_bytes()).or_default().push(c);
    }
    let has_claim_term = terms
        .iter()
        .any(|t| matches!(t, Term::Name { .. } | Term::Author(_)));

    let mut hits = Vec::new();
    for (subj_bytes, subj_claims) in by_subject {
        let subj = Hash::from_bytes(subj_bytes);
        let mut all_matched = true;
        let mut matched_ids: BTreeSet<[u8; 32]> = BTreeSet::new();
        for term in terms {
            match term {
                Term::Name { name, value } => {
                    let mut any = false;
                    for c in &subj_claims {
                        let val_ok = match value {
                            ValueMatch::Any => true,
                            ValueMatch::Bare => c.value.is_none(),
                            ValueMatch::Exact(v) => c.value.as_deref() == Some(*v),
                        };
                        if c.name == *name && val_ok {
                            any = true;
                            matched_ids.insert(*c.id.as_bytes());
                        }
                    }
                    if !any {
                        all_matched = false;
                        break;
                    }
                }
                Term::Author(author) => {
                    let mut any = false;
                    for c in &subj_claims {
                        if &c.author == author {
                            any = true;
                            matched_ids.insert(*c.id.as_bytes());
                        }
                    }
                    if !any {
                        all_matched = false;
                        break;
                    }
                }
                Term::SubjectKind(kind) => {
                    if subject_kind(&subj).as_deref() != Some(*kind) {
                        all_matched = false;
                        break;
                    }
                }
            }
        }
        if all_matched {
            let mut hit_claims: Vec<Claim> = subj_claims
                .into_iter()
                .filter(|c| !has_claim_term || matched_ids.contains(c.id.as_bytes()))
                .cloned()
                .collect();
            hit_claims.sort_by_key(|c| *c.id.as_bytes());
            hit_claims.dedup_by_key(|c| *c.id.as_bytes());
            hits.push(Hit {
                subject: subj,
                claims: hit_claims,
            });
        }
    }
    hits
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `live_claims` and `compacted_claims` must agree on arbitrary causal DAGs of
    /// `Set` and `Clear` ops regardless of arrival permutation, and a `Clear` must
    /// never remove a concurrent `Set` outside its causal past.
    #[test]
    fn prop_live_and_compacted_claims_equivalence_under_permutation(
        ops in prop::collection::vec((any::<bool>(), 0u8..4u8, 0u8..3u8, prop::option::of(0u8..3u8), any::<bool>()), 2..=12),
        reverse_input in any::<bool>(),
    ) {
        let mut applied: Vec<Applied> = Vec::new();
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        let mut set_ids: Vec<Hash> = Vec::new();

        for (idx, (is_clear, subj_idx, name_idx, val_idx, sees_prev)) in ops.into_iter().enumerate() {
            let id = hash_from(u16::try_from(idx + 1).unwrap());
            let author = author_from(u8::try_from((idx % 3) + 1).unwrap());

            let parent_list = if sees_prev && idx > 0 {
                vec![hash_from(u16::try_from(idx).unwrap())]
            } else {
                Vec::new()
            };
            parents.insert(id, parent_list);

            if is_clear && !set_ids.is_empty() {
                let target = set_ids[idx % set_ids.len()];
                applied.push(Applied {
                    id,
                    author,
                    op: TagOp::Clear { claims: vec![target] },
                });
            } else {
                set_ids.push(id);
                applied.push(Applied {
                    id,
                    author,
                    op: TagOp::Set {
                        subject: hash_from(100 + u16::from(subj_idx)),
                        name: format!("k{name_idx}"),
                        value: val_idx.map(|v| format!("v{v}")),
                    },
                });
            }
        }

        let live_fwd = live_claims(&applied, &parents);
        let compact_fwd = compacted_claims(&applied, &parents);
        prop_assert_eq!(&live_fwd, &compact_fwd);

        let mut permuted = applied;
        if reverse_input {
            permuted.reverse();
        } else if permuted.len() > 1 {
            permuted.rotate_left(1);
        }

        let live_perm = live_claims(&permuted, &parents);
        let compact_perm = compacted_claims(&permuted, &parents);
        prop_assert_eq!(&live_fwd, &live_perm);
        prop_assert_eq!(&live_fwd, &compact_perm);

        // A clear with an empty parent set has no causal past and cannot remove any set.
        let orphan_clear_id = hash_from(999);
        if let Some(&first_set) = set_ids.first() {
            let mut with_orphan = permuted;
            with_orphan.push(Applied {
                id: orphan_clear_id,
                author: author_from(9),
                op: TagOp::Clear { claims: vec![first_set] },
            });
            parents.insert(orphan_clear_id, Vec::new());
            prop_assert_eq!(live_claims(&with_orphan, &parents), live_fwd);
        }
    }

    /// `TagIndex`, `search`, and `search_terms` must match the brute-force reference
    /// oracle across `Any`/`Bare`/`Exact`, `Author`, and `SubjectKind` terms.
    #[test]
    fn prop_tag_index_and_search_exact_agreement(
        raw_claims in prop::collection::vec((0u8..4u8, 0u8..3u8, 0u8..3u8, prop::option::of(0u8..3u8)), 0..=14),
        query_name in 0u8..3u8,
        query_val_mode in 0u8..3u8,
        query_author in 0u8..3u8,
        include_kind in any::<bool>(),
    ) {
        let claims: Vec<Claim> = raw_claims
            .into_iter()
            .enumerate()
            .map(|(idx, (subj, author, name, val))| Claim {
                id: hash_from(u16::try_from(idx + 1).unwrap()),
                author: author_from(author + 1),
                subject: hash_from(200 + u16::from(subj)),
                name: format!("tag{name}"),
                value: val.map(|v| format!("val{v}")),
                scope: TagScope::Shared,
            })
            .collect();

        let index = TagIndex::new(&claims);
        prop_assert_eq!(index.len(), claims.len());
        prop_assert_eq!(index.is_empty(), claims.is_empty());

        let qname = format!("tag{query_name}");
        let vmatch = match query_val_mode {
            0 => ValueMatch::Any,
            1 => ValueMatch::Bare,
            _ => ValueMatch::Exact("val1"),
        };

        let single_actual = search(&claims, &qname, vmatch);
        let single_expected =
            reference_search_terms(&claims, &[Term::Name { name: &qname, value: vmatch }], |_| None);
        prop_assert_eq!(single_actual, single_expected);

        let kind_lookup = |subj: &Hash| {
            if subj.as_bytes()[1] % 2 == 0 {
                Some("document.put".to_owned())
            } else {
                Some("chat.message".to_owned())
            }
        };
        let mut terms = vec![
            Term::Name { name: &qname, value: vmatch },
            Term::Author(author_from(query_author + 1)),
        ];
        if include_kind {
            terms.push(Term::SubjectKind("document.put"));
        }
        let multi_actual = search_terms(&claims, &terms, kind_lookup);
        let multi_expected = reference_search_terms(&claims, &terms, kind_lookup);
        prop_assert_eq!(multi_actual, multi_expected);
    }

    /// `LocalClaim::id_for` must be deterministic and collision-resistant across
    /// boundary splits and `None` vs `Some("")`, and `as_claim` must preserve `Local` scope.
    #[test]
    fn prop_local_claim_id_collision_resistance_and_scope(
        left in "[a-z]{1,6}",
        mid in "[a-z]{1,6}",
        right in "[a-z]{1,6}",
        author_seed in any::<u8>(),
        subj_seed in any::<u16>(),
    ) {
        let author = author_from(author_seed);
        let subject = hash_from(subj_seed);

        let name1 = format!("{left}{mid}");
        let val1 = right.clone();
        let name2 = left;
        let val2 = format!("{mid}{right}");

        let id1 = LocalClaim::id_for(&author, &subject, &name1, Some(&val1));
        let id2 = LocalClaim::id_for(&author, &subject, &name2, Some(&val2));
        prop_assert_ne!(id1, id2);

        let id_none = LocalClaim::id_for(&author, &subject, &name1, None);
        let id_empty = LocalClaim::id_for(&author, &subject, &name1, Some(""));
        prop_assert_ne!(id_none, id_empty);

        let lc = LocalClaim {
            id: id1,
            author,
            subject,
            name: name1,
            value: Some(val1),
        };
        let claim = lc.as_claim();
        prop_assert_eq!(claim.scope, TagScope::Local);
        prop_assert_eq!(claim.id, id1);
    }

    /// `parse_search_query` must never panic on arbitrary strings, and `check_op`
    /// must enforce `MAX_NAME_BYTES`, `MAX_VALUE_BYTES`, and `MAX_CLEAR_CLAIMS`.
    #[test]
    fn prop_parse_search_query_and_check_op_boundaries(
        query in ".*",
        extra_bytes in 1usize..=16usize,
    ) {
        let _ = parse_search_query(&query);

        let ok_name = "a".repeat(MAX_NAME_BYTES);
        let bad_name = "a".repeat(MAX_NAME_BYTES + extra_bytes);
        let ok_val = "b".repeat(MAX_VALUE_BYTES);
        let bad_val = "b".repeat(MAX_VALUE_BYTES + extra_bytes);

        prop_assert!(check_op(
            SET_KIND,
            &TagOp::Set {
                subject: hash_from(1),
                name: ok_name.clone(),
                value: Some(ok_val),
            }
        ).is_ok(), "assertion failed");
        prop_assert!(check_op(
            SET_KIND,
            &TagOp::Set {
                subject: hash_from(1),
                name: bad_name,
                value: None,
            }
        ).is_err(), "assertion failed");
        prop_assert!(check_op(
            SET_KIND,
            &TagOp::Set {
                subject: hash_from(1),
                name: ok_name,
                value: Some(bad_val),
            }
        ).is_err(), "assertion failed");

        let too_many: Vec<Hash> = (0..=(MAX_CLEAR_CLAIMS))
            .map(|i| hash_from(u16::try_from(i).unwrap()))
            .collect();
        prop_assert!(check_op(CLEAR_KIND, &TagOp::Clear { claims: too_many }).is_err(), "assertion failed");
    }
}
