#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::search`.
//!
//! Verifies permutation invariance, canonical subject/claim ordering,
//! whole-field NUL-byte boundary isolation, bare vs. empty-string distinction,
//! multi-term AND conjunction, and `subject_kind` memoization.

use std::cell::RefCell;
use std::collections::HashMap;

use id_store::search::{Term, ValueMatch, search, search_terms};
use id_store::tag_claims::{Claim, TagScope};
use p2panda_core::Hash;
use proptest::prelude::*;

const NAMES: [&str; 4] = ["city", "role", "a", "a\0b"];
const VALUES: [Option<&str>; 5] = [None, Some(""), Some("a"), Some("a\0b"), Some("seattle")];

fn arb_claim(id_seed: u8) -> impl Strategy<Value = Claim> {
    (0u8..4, 0u8..3, 0usize..NAMES.len(), 0usize..VALUES.len()).prop_map(
        move |(subj, author, name_idx, val_idx)| Claim {
            id: Hash::from_bytes([id_seed; 32]),
            author: [author; 32],
            subject: Hash::from_bytes([subj; 32]),
            name: NAMES[name_idx].to_owned(),
            value: VALUES[val_idx].map(str::to_owned),
            scope: TagScope::Shared,
        },
    )
}

fn arb_claims() -> impl Strategy<Value = Vec<Claim>> {
    (1usize..=10).prop_flat_map(|len| {
        (0..len)
            .map(|i| arb_claim(u8::try_from(i + 1).unwrap()))
            .collect::<Vec<_>>()
    })
}

fn shuffle_claims(claims: &[Claim], seed: u64) -> Vec<Claim> {
    let mut out = claims.to_vec();
    let mut state = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    for i in (1..out.len()).rev() {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        let j = usize::try_from(state % u64::try_from(i + 1).unwrap()).unwrap();
        out.swap(i, j);
    }
    out
}

proptest! {
    #[test]
    fn prop_search_permutation_invariance_and_canonical_order(
        claims in arb_claims(),
        shuffle_seed in any::<u64>(),
        name_idx in 0usize..NAMES.len(),
        val_mode in 0usize..6,
    ) {
        let name = NAMES[name_idx];
        let matcher = match val_mode {
            0 => ValueMatch::Any,
            1 => ValueMatch::Bare,
            2 => ValueMatch::Exact(""),
            3 => ValueMatch::Exact("a"),
            4 => ValueMatch::Exact("a\0b"),
            _ => ValueMatch::Exact("seattle"),
        };

        let shuffled = shuffle_claims(&claims, shuffle_seed);
        let hits_orig = search(&claims, name, matcher);
        let hits_shuf = search(&shuffled, name, matcher);
        prop_assert_eq!(&hits_orig, &hits_shuf);

        // Hits must be strictly sorted by subject bytes, and claims within each
        // hit strictly sorted by claim ID bytes.
        prop_assert!(
            hits_orig
                .windows(2)
                .all(|w| w[0].subject.as_bytes() < w[1].subject.as_bytes())
        );
        for hit in &hits_orig {
            prop_assert!(!hit.claims.is_empty());
            prop_assert!(
                hit.claims
                    .windows(2)
                    .all(|w| w[0].id.as_bytes() < w[1].id.as_bytes())
            );
            for claim in &hit.claims {
                prop_assert_eq!(claim.subject, hit.subject);
                prop_assert_eq!(claim.name.as_str(), name);
                match matcher {
                    ValueMatch::Any => {}
                    ValueMatch::Bare => prop_assert_eq!(claim.value.as_deref(), None),
                    ValueMatch::Exact(v) => prop_assert_eq!(claim.value.as_deref(), Some(v)),
                }
            }
        }
    }

    #[test]
    fn prop_whole_field_nul_and_bare_vs_empty_isolation(
        subj in any::<u8>(),
        author in any::<u8>(),
    ) {
        let subject = Hash::from_bytes([subj; 32]);
        let claims = vec![
            Claim {
                id: Hash::from_bytes([1; 32]),
                author: [author; 32],
                subject,
                name: "a".to_owned(),
                value: None,
                scope: TagScope::Shared,
            },
            Claim {
                id: Hash::from_bytes([2; 32]),
                author: [author; 32],
                subject,
                name: "a".to_owned(),
                value: Some(String::new()),
                scope: TagScope::Shared,
            },
            Claim {
                id: Hash::from_bytes([3; 32]),
                author: [author; 32],
                subject,
                name: "a".to_owned(),
                value: Some("a\0b".to_owned()),
                scope: TagScope::Shared,
            },
            Claim {
                id: Hash::from_bytes([4; 32]),
                author: [author; 32],
                subject,
                name: "a\0b".to_owned(),
                value: Some("a".to_owned()),
                scope: TagScope::Shared,
            },
        ];

        let bare = search(&claims, "a", ValueMatch::Bare);
        prop_assert_eq!(bare.len(), 1);
        prop_assert_eq!(bare[0].claims.len(), 1);
        prop_assert_eq!(bare[0].claims[0].id, Hash::from_bytes([1; 32]));

        let empty = search(&claims, "a", ValueMatch::Exact(""));
        prop_assert_eq!(empty.len(), 1);
        prop_assert_eq!(empty[0].claims.len(), 1);
        prop_assert_eq!(empty[0].claims[0].id, Hash::from_bytes([2; 32]));

        let exact_a = search(&claims, "a", ValueMatch::Exact("a"));
        prop_assert!(exact_a.is_empty());

        let exact_nul = search(&claims, "a", ValueMatch::Exact("a\0b"));
        prop_assert_eq!(exact_nul.len(), 1);
        prop_assert_eq!(exact_nul[0].claims[0].id, Hash::from_bytes([3; 32]));
    }

    #[test]
    fn prop_search_terms_and_conjunction_and_kind_memoization(
        claims in arb_claims(),
        target_author in 0u8..3,
        name_idx in 0usize..NAMES.len(),
    ) {
        let name = NAMES[name_idx];
        let author = [target_author; 32];

        // Empty term set returns every subject present in `claims` with all its claims.
        let all_hits = search_terms(&claims, &[], |_| None);
        let total_claims_returned: usize = all_hits.iter().map(|h| h.claims.len()).sum();
        prop_assert_eq!(total_claims_returned, claims.len());

        // Repeated SubjectKind terms must invoke the lookup at most once per subject.
        let call_counts: RefCell<HashMap<Hash, usize>> = RefCell::new(HashMap::new());
        let terms = [
            Term::Name {
                name,
                value: ValueMatch::Any,
            },
            Term::Author(author),
            Term::SubjectKind("document.put"),
            Term::SubjectKind("document.put"),
        ];
        let hits = search_terms(&claims, &terms, |subject| {
            *call_counts.borrow_mut().entry(*subject).or_insert(0) += 1;
            if subject.as_bytes()[0] % 2 == 0 {
                Some("document.put".to_owned())
            } else {
                Some("chat.message".to_owned())
            }
        });

        for &count in call_counts.borrow().values() {
            prop_assert!(count <= 1, "subject_kind called {count} times for one subject");
        }
        for hit in &hits {
            prop_assert_eq!(hit.subject.as_bytes()[0] % 2, 0);
            prop_assert!(hit.claims.iter().any(|c| c.name == name));
            prop_assert!(hit.claims.iter().any(|c| c.author == author));
        }
    }
}
