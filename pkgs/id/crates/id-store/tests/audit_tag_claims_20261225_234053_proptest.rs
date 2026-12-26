//! Property-based audit tests for `id_store::tag_claims`.
//!
//! Covers scope parsing and serde roundtrips, deterministic length-prefixed
//! `LocalClaim::id_for` derivation, `check_op` / `check_text` validation limits
//! and NFC enforcement, `causal_past` graph closure and cycle safety,
//! equivalence between `live_claims` and `compacted_claims` across DAGs,
//! cyclic graphs (#6709), and duplicate event IDs (#4359), and observed-remove
//! causal visibility semantics.

use std::collections::{HashMap, HashSet};

use id_store::tag_claims::{
    Applied, CLEAR_KIND, LocalClaim, MAX_CLEAR_CLAIMS, MAX_NAME_BYTES, MAX_VALUE_BYTES, SET_KIND,
    TagError, TagOp, TagScope, causal_past, check_op, check_text, compacted_claims, is_tag_kind,
    live_claims,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_from_u8(byte: u8) -> Hash {
    Hash::from_bytes([byte; 32])
}

fn hash_from_usize(index: usize) -> Hash {
    let mut bytes = [0u8; 32];
    let index_bytes = index.to_be_bytes();
    let start = bytes.len().saturating_sub(index_bytes.len());
    if let Some(dst) = bytes.get_mut(start..) {
        dst.copy_from_slice(&index_bytes);
    }
    Hash::from_bytes(bytes)
}

proptest! {
    #[test]
    fn prop_tag_scope_roundtrip_and_case_insensitive_parse(
        is_local in any::<bool>(),
        other in "[a-zA-Z0-9_-]{0,16}",
    ) {
        let scope = if is_local {
            TagScope::Local
        } else {
            TagScope::Shared
        };
        prop_assert_eq!(TagScope::parse(scope.as_str()), Ok(scope));
        prop_assert_eq!(
            TagScope::parse(&scope.as_str().to_ascii_uppercase()),
            Ok(scope)
        );

        let encoded = serde_json::to_string(&scope);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            prop_assert_eq!(&json, &format!("\"{}\"", scope.as_str()));
            let decoded: Result<TagScope, _> = serde_json::from_str(&json);
            prop_assert!(matches!(decoded, Ok(parsed) if parsed == scope));
        }

        let lower = other.to_ascii_lowercase();
        if lower != "shared" && lower != "local" {
            prop_assert!(matches!(TagScope::parse(&other), Err(TagError::Field(_))));
        }
    }

    #[test]
    fn prop_local_claim_id_deterministic_and_length_prefixed(
        author in any::<[u8; 32]>(),
        subject_bytes in any::<[u8; 32]>(),
        a in "[a-z]{1,8}",
        b in "[a-z]{1,8}",
        c in "[a-z]{1,8}",
    ) {
        let subject = Hash::from_bytes(subject_bytes);
        let id_first = LocalClaim::id_for(&author, &subject, &a, Some(&c));
        let id_second = LocalClaim::id_for(&author, &subject, &a, Some(&c));
        prop_assert_eq!(id_first, id_second);

        let ab = format!("{a}{b}");
        let bc = format!("{b}{c}");
        let split_left = LocalClaim::id_for(&author, &subject, &ab, Some(&c));
        let split_right = LocalClaim::id_for(&author, &subject, &a, Some(&bc));
        prop_assert_ne!(split_left, split_right);

        let bare = LocalClaim::id_for(&author, &subject, &a, None);
        let empty_value = LocalClaim::id_for(&author, &subject, &a, Some(""));
        prop_assert_ne!(bare, empty_value);

        let local = LocalClaim {
            id: id_first,
            author,
            subject,
            name: a.clone(),
            value: Some(c.clone()),
        };
        let claim = local.as_claim();
        prop_assert_eq!(claim.id, id_first);
        prop_assert_eq!(claim.author, author);
        prop_assert_eq!(claim.subject, subject);
        prop_assert_eq!(claim.name, a);
        prop_assert_eq!(claim.value, Some(c));
        prop_assert_eq!(claim.scope, TagScope::Local);
    }

    #[test]
    fn prop_check_op_enforces_kind_limits_and_uniqueness(
        name_len in 0usize..=(MAX_NAME_BYTES + 16),
        val_len in proptest::option::of(0usize..=(MAX_VALUE_BYTES + 16)),
        clear_count in 0usize..=(MAX_CLEAR_CLAIMS + 8),
        other_kind in "[a-z.]{0,16}",
        subject_byte in any::<u8>(),
    ) {
        prop_assert!(is_tag_kind(SET_KIND));
        prop_assert!(is_tag_kind(CLEAR_KIND));

        let name = "a".repeat(name_len);
        let value = val_len.map(|len| "v".repeat(len));
        let set_op = TagOp::Set {
            subject: hash_from_u8(subject_byte),
            name,
            value,
        };
        let claims: Vec<Hash> = (0..clear_count).map(hash_from_usize).collect();
        let clear_op = TagOp::Clear { claims: claims.clone() };

        if other_kind != SET_KIND && other_kind != CLEAR_KIND {
            prop_assert!(!is_tag_kind(&other_kind));
            prop_assert!(matches!(
                check_op(&other_kind, &set_op),
                Err(TagError::KindMismatch { .. })
            ,
                "expected KindMismatch"
            ));
            prop_assert!(matches!(
                check_op(&other_kind, &clear_op),
                Err(TagError::KindMismatch { .. })
            ,
                "expected KindMismatch"
            ));
        }

        prop_assert!(matches!(
            check_op(SET_KIND, &clear_op),
            Err(TagError::KindMismatch { .. })
        ,
            "expected KindMismatch"
        ));
        prop_assert!(matches!(
            check_op(CLEAR_KIND, &set_op),
            Err(TagError::KindMismatch { .. })
        ,
            "expected KindMismatch"
        ));

        let set_valid = (1..=MAX_NAME_BYTES).contains(&name_len)
            && val_len.is_none_or(|len| len <= MAX_VALUE_BYTES);
        prop_assert_eq!(check_op(SET_KIND, &set_op).is_ok(), set_valid);

        // NFD decomposed "e\u{0301}" must be rejected as non-NFC.
        prop_assert!(matches!(
            check_text("name", "e\u{0301}", 1, MAX_NAME_BYTES),
            Err(TagError::Field(_))
        ,
            "expected Field error"
        ));

        let clear_valid = (1..=MAX_CLEAR_CLAIMS).contains(&clear_count);
        prop_assert_eq!(check_op(CLEAR_KIND, &clear_op).is_ok(), clear_valid);

        if (1..MAX_CLEAR_CLAIMS).contains(&clear_count)
            && let Some(first_claim) = claims.first().copied()
        {
            let mut dup_claims = claims;
            dup_claims.push(first_claim);
            prop_assert!(matches!(
                check_op(CLEAR_KIND, &TagOp::Clear { claims: dup_claims }),
                Err(TagError::Field(_))
            ,
                "expected Field error"
            ));
        }
    }

    #[test]
    fn prop_causal_past_reflexive_transitive_and_cycle_safe(
        adj in prop::collection::vec(prop::collection::vec(0u8..12, 0..4), 1..=12),
        starts in prop::collection::vec(0u8..12, 1..=4),
        extra in 0u8..12,
    ) {
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        for (node_byte, nbrs) in (0u8..).zip(adj.iter()) {
            parents.insert(
                hash_from_u8(node_byte),
                nbrs.iter().copied().map(hash_from_u8).collect(),
            );
        }
        let start_hashes: Vec<Hash> = starts.iter().copied().map(hash_from_u8).collect();
        let past = causal_past(&start_hashes, &parents);

        // Reflexive: every start node is in its own causal past.
        for s in &start_hashes {
            prop_assert!(past.contains(s));
        }
        // Closed under parent links.
        for node in &past {
            if let Some(named) = parents.get(node) {
                for parent in named {
                    prop_assert!(past.contains(parent));
                }
            }
        }
        // Idempotent under re-application.
        let past_vec: Vec<Hash> = past.iter().copied().collect();
        prop_assert_eq!(causal_past(&past_vec, &parents), past.clone());

        // Monotonic when adding another starting node.
        let mut extended = start_hashes;
        extended.push(hash_from_u8(extra));
        let extended_past = causal_past(&extended, &parents);
        prop_assert!(past.is_subset(&extended_past));
    }

    #[test]
    fn prop_compacted_matches_live_claims_on_dags_and_cyclic_graphs(
        ops_spec in prop::collection::vec(
            (0u8..10, any::<bool>(), 0u8..10, prop::collection::vec(0u8..10, 0..4)),
            0..16,
        ),
        edges in prop::collection::vec((0u8..10, prop::collection::vec(0u8..10, 0..3)), 0..12),
    ) {
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        for (node, nbrs) in &edges {
            parents
                .entry(hash_from_u8(*node))
                .or_default()
                .extend(nbrs.iter().copied().map(hash_from_u8));
        }

        let applied: Vec<Applied> = ops_spec
            .iter()
            .enumerate()
            .map(|(idx, (id_b, is_clear, subj_b, targets))| {
                let op = if *is_clear {
                    TagOp::Clear {
                        claims: targets.iter().copied().map(hash_from_u8).collect(),
                    }
                } else {
                    TagOp::Set {
                        subject: hash_from_u8(*subj_b),
                        name: format!("tag-{idx}"),
                        value: Some(format!("v{subj_b}")),
                    }
                };
                Applied {
                    id: hash_from_u8(*id_b),
                    author: [*id_b; 32],
                    op,
                }
            })
            .collect();

        let live = live_claims(&applied, &parents);
        let compacted = compacted_claims(&applied, &parents);
        prop_assert_eq!(&live, &compacted);

        // Strictly sorted by claim ID bytes and always Shared scope.
        prop_assert!(live.windows(2).all(|w| w[0].id.as_bytes() < w[1].id.as_bytes()));
        prop_assert!(live.iter().all(|c| c.scope == TagScope::Shared));

        // When event IDs are unique, folding is order-independent.
        let mut seen_ids = HashSet::new();
        if applied.iter().all(|e| seen_ids.insert(e.id)) {
            let mut reversed = applied;
            reversed.reverse();
            prop_assert_eq!(live_claims(&reversed, &parents), live.clone());
            prop_assert_eq!(compacted_claims(&reversed, &parents), live);
        }
    }

    #[test]
    fn prop_observed_remove_semantics_concurrent_set_survives_clear(
        chain_len in 0u8..=6,
        subject_b in any::<u8>(),
        name in "[a-z]{1,12}",
    ) {
        let set_id = hash_from_u8(1);
        let clear_id = hash_from_u8(200);
        let applied = vec![
            Applied {
                id: set_id,
                author: [1; 32],
                op: TagOp::Set {
                    subject: hash_from_u8(subject_b),
                    name,
                    value: None,
                },
            },
            Applied {
                id: clear_id,
                author: [2; 32],
                op: TagOp::Clear {
                    claims: vec![set_id],
                },
            },
        ];

        // Concurrent clear (set_id not in clear_id's causal past): set survives.
        let concurrent_parents: HashMap<Hash, Vec<Hash>> = HashMap::from([
            (set_id, Vec::new()),
            (clear_id, Vec::new()),
        ]);
        let concurrent_live = live_claims(&applied, &concurrent_parents);
        let concurrent_compacted = compacted_claims(&applied, &concurrent_parents);
        prop_assert_eq!(&concurrent_live, &concurrent_compacted);
        prop_assert_eq!(concurrent_live.len(), 1);
        prop_assert_eq!(concurrent_live[0].id, set_id);

        // Causal clear (set_id reachable via `chain_len` intermediate events): set removed.
        let mut causal_parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        causal_parents.insert(set_id, Vec::new());
        let mut prev = set_id;
        for step in 0..chain_len {
            let mid = hash_from_u8(10u8.saturating_add(step));
            causal_parents.insert(mid, vec![prev]);
            prev = mid;
        }
        causal_parents.insert(clear_id, vec![prev]);

        let causal_live = live_claims(&applied, &causal_parents);
        let causal_compacted = compacted_claims(&applied, &causal_parents);
        prop_assert_eq!(&causal_live, &causal_compacted);
        prop_assert!(causal_live.is_empty());
    }
}
