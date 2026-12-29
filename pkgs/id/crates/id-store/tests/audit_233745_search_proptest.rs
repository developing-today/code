#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::search` (`search` and `search_terms`).

use id_core::waiting::AuthorKey;
use id_store::search::{Term, ValueMatch, search, search_terms};
use id_store::tag_claims::{Claim, TagScope};
use p2panda_core::Hash;
use proptest::prelude::*;

#[derive(Debug, Clone)]
struct ClaimSpec {
    id_seed: u8,
    author_seed: u8,
    subject_seed: u8,
    name: String,
    value: Option<String>,
    local: bool,
}

fn claim_spec_strategy() -> impl Strategy<Value = ClaimSpec> {
    (
        any::<u8>(),
        0u8..4,
        0u8..5,
        prop_oneof![
            Just("city".to_owned()),
            Just("status".to_owned()),
            Just("topic".to_owned()),
        ],
        prop_oneof![
            Just(None),
            Just(Some("osseo".to_owned())),
            Just(Some("open".to_owned())),
            Just(Some("rust".to_owned())),
        ],
        any::<bool>(),
    )
        .prop_map(
            |(id_seed, author_seed, subject_seed, name, value, local)| ClaimSpec {
                id_seed,
                author_seed,
                subject_seed,
                name,
                value,
                local,
            },
        )
}

fn materialize_unique_claims(specs: &[ClaimSpec]) -> Vec<Claim> {
    specs
        .iter()
        .enumerate()
        .map(|(idx, spec)| {
            let mut id_bytes = [0u8; 32];
            id_bytes[0] = spec.id_seed;
            id_bytes[1..9].copy_from_slice(&(idx as u64).to_le_bytes());
            let mut subj_bytes = [0u8; 32];
            subj_bytes[0] = spec.subject_seed;
            let author: AuthorKey = [spec.author_seed; 32];
            Claim {
                id: Hash::from_bytes(id_bytes),
                author,
                subject: Hash::from_bytes(subj_bytes),
                name: spec.name.clone(),
                value: spec.value.clone(),
                scope: if spec.local {
                    TagScope::Local
                } else {
                    TagScope::Shared
                },
            }
        })
        .collect()
}

proptest! {
    #[test]
    fn search_is_order_independent_and_deterministically_sorted(
        specs in prop::collection::vec(claim_spec_strategy(), 0..24),
        target_name in prop_oneof![Just("city"), Just("status"), Just("topic"), Just("missing")],
        mode in 0u8..3,
    ) {
        let claims = materialize_unique_claims(&specs);
        let mut reversed = claims.clone();
        reversed.reverse();

        let matcher = match mode {
            0 => ValueMatch::Any,
            1 => ValueMatch::Bare,
            _ => ValueMatch::Exact("open"),
        };

        let hits_a = search(&claims, target_name, matcher);
        let hits_b = search(&reversed, target_name, matcher);
        prop_assert_eq!(&hits_a, &hits_b);

        for pair in hits_a.windows(2) {
            prop_assert!(pair[0].subject.as_bytes() < pair[1].subject.as_bytes());
        }
        for hit in &hits_a {
            prop_assert!(!hit.claims.is_empty());
            for pair in hit.claims.windows(2) {
                prop_assert!(pair[0].id.as_bytes() < pair[1].id.as_bytes());
            }
            for claim in &hit.claims {
                prop_assert_eq!(claim.subject, hit.subject);
                prop_assert_eq!(claim.name.as_str(), target_name);
                match matcher {
                    ValueMatch::Any => {}
                    ValueMatch::Bare => prop_assert!(claim.value.is_none()),
                    ValueMatch::Exact(v) => prop_assert_eq!(claim.value.as_deref(), Some(v)),
                }
            }
        }
    }

    #[test]
    fn search_matches_single_name_search_terms(
        specs in prop::collection::vec(claim_spec_strategy(), 0..24),
        target_name in prop_oneof![Just("city"), Just("status"), Just("topic")],
        mode in 0u8..3,
    ) {
        let claims = materialize_unique_claims(&specs);
        let matcher = match mode {
            0 => ValueMatch::Any,
            1 => ValueMatch::Bare,
            _ => ValueMatch::Exact("rust"),
        };

        let direct = search(&claims, target_name, matcher);
        let via_terms = search_terms(
            &claims,
            &[Term::Name {
                name: target_name,
                value: matcher,
            }],
            |_| None,
        );
        prop_assert_eq!(direct, via_terms);
    }

    #[test]
    fn search_terms_and_semantics_are_monotonic_and_commutative(
        specs in prop::collection::vec(claim_spec_strategy(), 0..24),
        author_seed in 0u8..4,
    ) {
        let claims = materialize_unique_claims(&specs);
        let t_name = Term::Name {
            name: "status",
            value: ValueMatch::Any,
        };
        let t_author = Term::Author([author_seed; 32]);
        let t_kind = Term::SubjectKind("note");

        let kind_fn = |h: &Hash| {
            if h.as_bytes()[0] % 2 == 0 {
                Some("note".to_owned())
            } else {
                Some("chat".to_owned())
            }
        };

        let all_hits = search_terms(&claims, &[], kind_fn);
        let name_hits = search_terms(&claims, &[t_name], kind_fn);
        let ab = search_terms(&claims, &[t_name, t_author, t_kind], kind_fn);
        let ba = search_terms(&claims, &[t_kind, t_author, t_name], kind_fn);

        prop_assert_eq!(&ab, &ba);
        prop_assert!(ab.len() <= name_hits.len());
        prop_assert!(name_hits.len() <= all_hits.len());

        for hit in &ab {
            let subject_kind = kind_fn(&hit.subject);
            prop_assert_eq!(subject_kind.as_deref(), Some("note"));
            let has_name = hit.claims.iter().any(|c| c.name == "status");
            let has_author = hit.claims.iter().any(|c| c.author == [author_seed; 32]);
            prop_assert!(has_name);
            prop_assert!(has_author);
        }
    }
}
