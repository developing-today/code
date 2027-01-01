//! Pass 6 property-based audit tests for `id_store::tag_claims` (#182, #184, #1793, #4359, #6709, #4405).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::tag_claims::{
    Applied, CLEAR_KIND, LocalClaim, MAX_CLEAR_CLAIMS, MAX_NAME_BYTES, MAX_VALUE_BYTES, SET_KIND,
    TagError, TagOp, TagScope, causal_past, check_op, check_text, compacted_claims, is_tag_kind,
    live_claims,
};
use p2panda_core::Hash;
use proptest::prelude::*;
use std::collections::{HashMap, HashSet};

fn h(n: u8) -> Hash {
    Hash::from_bytes([n; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn tag_scope_parse_case_insensitive_and_roundtrip(
        upper_mask in 0u8..64,
        is_local in any::<bool>(),
    ) {
        let base = if is_local { "local" } else { "shared" };
        let varied: String = base
            .chars()
            .enumerate()
            .map(|(i, ch)| {
                if (upper_mask >> (i % 6)) & 1 == 1 {
                    ch.to_ascii_uppercase()
                } else {
                    ch
                }
            })
            .collect();
        let parsed = TagScope::parse(&varied).unwrap();
        let expected = if is_local { TagScope::Local } else { TagScope::Shared };
        prop_assert_eq!(parsed, expected);
        prop_assert_eq!(parsed.as_str(), base);
        prop_assert_eq!(TagScope::parse(parsed.as_str()).unwrap(), expected);
    }

    #[test]
    fn local_claim_id_for_injective_length_prefixed_and_as_claim(
        author in prop::array::uniform32(any::<u8>()),
        subject_b in any::<u8>(),
        name in "[a-z]{1,16}",
        value in prop::option::of("[a-z]{0,16}"),
    ) {
        let subject = h(subject_b);
        let id1 = LocalClaim::id_for(&author, &subject, &name, value.as_deref());
        let id2 = LocalClaim::id_for(&author, &subject, &name, value.as_deref());
        prop_assert_eq!(id1, id2);

        // Option::Some("") must differ from Option::None.
        let id_none = LocalClaim::id_for(&author, &subject, &name, None);
        let id_empty = LocalClaim::id_for(&author, &subject, &name, Some(""));
        prop_assert_ne!(id_none, id_empty);

        let local = LocalClaim {
            id: id1,
            author,
            subject,
            name: name.clone(),
            value: value.clone(),
        };
        let claim = local.as_claim();
        prop_assert_eq!(claim.id, id1);
        prop_assert_eq!(claim.author, author);
        prop_assert_eq!(claim.subject, subject);
        prop_assert_eq!(claim.name, name);
        prop_assert_eq!(claim.value, value);
        prop_assert_eq!(claim.scope, TagScope::Local);
    }

    #[test]
    fn check_op_and_check_text_boundary_rules(
        name_len in 0usize..=(MAX_NAME_BYTES + 2),
        value_len in 0usize..=(MAX_VALUE_BYTES + 2),
        clear_len in 0usize..=(MAX_CLEAR_CLAIMS + 2),
    ) {
        let name = "a".repeat(name_len);
        let val = "b".repeat(value_len);
        let set_op = TagOp::Set {
            subject: h(1),
            name,
            value: Some(val),
        };
        let set_res = check_op(SET_KIND, &set_op);
        let set_valid = (1..=MAX_NAME_BYTES).contains(&name_len) && value_len <= MAX_VALUE_BYTES;
        prop_assert_eq!(set_res.is_ok(), set_valid);

        let claims: Vec<Hash> = (0..clear_len)
            .map(|i| {
                let mut bytes = [0u8; 32];
                bytes[0..8].copy_from_slice(&(i as u64).to_be_bytes());
                Hash::from_bytes(bytes)
            })
            .collect();
        let clear_op = TagOp::Clear { claims };
        let clear_res = check_op(CLEAR_KIND, &clear_op);
        let clear_valid = (1..=MAX_CLEAR_CLAIMS).contains(&clear_len);
        prop_assert_eq!(clear_res.is_ok(), clear_valid);

        // Kind mismatch check
        let kind_mismatch = matches!(
            check_op(CLEAR_KIND, &set_op),
            Err(TagError::KindMismatch { .. })
        );
        prop_assert!(kind_mismatch);
    }

    #[test]
    fn live_claims_and_compacted_claims_agree_on_random_dags_and_duplicates(
        node_specs in prop::collection::vec(
            (any::<bool>(), prop::collection::vec(0usize..12, 0..=3), prop::collection::vec(0usize..12, 0..=3)),
            1..=10
        ),
        duplicate_idx in prop::option::of(0usize..10),
    ) {
        let n = node_specs.len();
        let ids: Vec<Hash> = (0..n).map(|i| h(u8::try_from(i + 1).unwrap())).collect();
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        let mut applied: Vec<Applied> = Vec::new();

        for (i, (is_clear, raw_parents, raw_targets)) in node_specs.iter().enumerate() {
            // Strictly lower indices guarantee an acyclic DAG.
            let p_list: Vec<Hash> = raw_parents
                .iter()
                .filter(|&&p| p < i)
                .map(|&p| ids[p])
                .collect();
            parents.insert(ids[i], p_list);

            let op = if *is_clear {
                let targets: Vec<Hash> = raw_targets
                    .iter()
                    .map(|&t| ids[t % n])
                    .collect();
                TagOp::Clear { claims: targets }
            } else {
                TagOp::Set {
                    subject: h(200),
                    name: format!("k{i}"),
                    value: Some(format!("v{i}")),
                }
            };
            applied.push(Applied {
                id: ids[i],
                author: [u8::try_from(i + 1).unwrap(); 32],
                op,
            });
        }

        // Exercise #4359 repeated-ID last-entry-wins normalization.
        if let Some(idx) = duplicate_idx {
            let slot = idx % n;
            applied.push(Applied {
                id: ids[slot],
                author: [99u8; 32],
                op: TagOp::Set {
                    subject: h(201),
                    name: "override".to_owned(),
                    value: None,
                },
            });
        }

        let reference = live_claims(&applied, &parents);
        let fast = compacted_claims(&applied, &parents);
        prop_assert_eq!(&reference, &fast);

        // Output must be sorted by claim ID bytes with no duplicates.
        for pair in reference.windows(2) {
            prop_assert!(pair[0].id.as_bytes() < pair[1].id.as_bytes());
        }
    }

    #[test]
    fn compacted_claims_matches_live_claims_on_cyclic_parents(
        cycle_len in 1usize..=4,
    ) {
        let ids: Vec<Hash> = (0..cycle_len).map(|i| h(u8::try_from(i + 10).unwrap())).collect();
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        let mut applied: Vec<Applied> = Vec::new();
        for i in 0..cycle_len {
            let next = (i + 1) % cycle_len;
            parents.insert(ids[i], vec![ids[next]]);
            let op = if i % 2 == 0 {
                TagOp::Set {
                    subject: h(250),
                    name: format!("c{i}"),
                    value: None,
                }
            } else {
                TagOp::Clear {
                    claims: vec![ids[0]],
                }
            };
            applied.push(Applied {
                id: ids[i],
                author: [1u8; 32],
                op,
            });
        }

        let reference = live_claims(&applied, &parents);
        let fast = compacted_claims(&applied, &parents);
        prop_assert_eq!(reference, fast);
    }

    #[test]
    fn causal_past_reflexivity_and_transitivity(
        edges in prop::collection::vec((0u8..6, 0u8..6), 0..=12),
        start_idx in 0u8..6,
    ) {
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        for (a, b) in edges {
            parents.entry(h(a + 1)).or_default().push(h(b + 1));
        }
        let start = h(start_idx + 1);
        let past: HashSet<Hash> = causal_past(&[start], &parents);
        prop_assert!(past.contains(&start));
        for node in &past {
            if let Some(named) = parents.get(node) {
                for parent in named {
                    prop_assert!(past.contains(parent));
                }
            }
        }
    }
}

#[test]
fn local_claim_length_prefix_and_nfc_checks() {
    assert!(is_tag_kind(SET_KIND));
    assert!(is_tag_kind(CLEAR_KIND));
    assert!(!is_tag_kind("tag.delete"));

    // Length-prefix domain separation: ("a", Some("bc")) != ("ab", Some("c"))
    let author = [7u8; 32];
    let subject = h(1);
    assert_ne!(
        LocalClaim::id_for(&author, &subject, "a", Some("bc")),
        LocalClaim::id_for(&author, &subject, "ab", Some("c")),
    );

    // NFD string rejected by check_text
    assert!(matches!(
        check_text("name", "e\u{0301}", 1, MAX_NAME_BYTES),
        Err(TagError::Field(_))
    ));
    assert!(check_text("name", "\u{00e9}", 1, MAX_NAME_BYTES).is_ok());
}
