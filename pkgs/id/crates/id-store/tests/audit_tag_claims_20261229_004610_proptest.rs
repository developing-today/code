//! Property-based audit suite for [`id_store::tag_claims`].
//!
//! Validates `TagScope` parsing/serde round-trips, `LocalClaim::id_for`
//! determinism and domain/length-prefixed injectivity, `check_op`/`check_text`
//! boundary and NFC enforcement, `causal_past` closure and cycle safety, and
//! equivalence, permutation invariance, and cyclic/duplicate-ID agreement
//! between [`live_claims`] and [`compacted_claims`].

use std::collections::{HashMap, HashSet};
use std::fmt::Display;

use id_store::tag_claims::{
    Applied, CLEAR_KIND, LocalClaim, MAX_CLEAR_CLAIMS, MAX_NAME_BYTES, MAX_VALUE_BYTES, SET_KIND,
    TagError, TagOp, TagScope, causal_past, check_op, check_text, compacted_claims, is_tag_kind,
    live_claims,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn fail_err<E: Display>(context: &str, err: E) -> TestCaseError {
    TestCaseError::fail(format!("{context}: {err}"))
}

fn node_hash(idx: usize, salt: u8) -> Hash {
    let mut bytes = [0u8; 32];
    let idx_bytes = idx.to_be_bytes();
    for (dst, src) in bytes.iter_mut().zip(idx_bytes.iter()) {
        *dst = *src;
    }
    if let Some(last) = bytes.last_mut() {
        *last = salt;
    }
    Hash::from_bytes(bytes)
}

fn apply_case_mask(word: &str, mask: u8) -> String {
    let mut out = String::with_capacity(word.len());
    for (idx, ch) in word.chars().enumerate() {
        let bit = 1u8
            .checked_shl(u32::try_from(idx).unwrap_or(0))
            .unwrap_or(0);
        if (mask & bit) != 0 {
            out.push(ch.to_ascii_uppercase());
        } else {
            out.push(ch.to_ascii_lowercase());
        }
    }
    out
}

fn build_random_graph(
    node_count: usize,
    salt: u8,
    op_kinds: &[bool],
    edge_pairs: &[(usize, usize)],
    target_pairs: &[(usize, usize)],
    acyclic_only: bool,
) -> (Vec<Applied>, HashMap<Hash, Vec<Hash>>) {
    let ids: Vec<Hash> = (0..node_count).map(|i| node_hash(i, salt)).collect();
    let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
    for &(child_raw, parent_raw) in edge_pairs {
        let child = child_raw % node_count;
        let parent = parent_raw % node_count;
        if acyclic_only && parent >= child {
            continue;
        }
        if let (Some(child_id), Some(parent_id)) = (ids.get(child), ids.get(parent)) {
            parents.entry(*child_id).or_default().push(*parent_id);
        }
    }

    let mut clear_targets: HashMap<usize, Vec<Hash>> = HashMap::new();
    for &(clear_raw, target_raw) in target_pairs {
        let clear_idx = clear_raw % node_count;
        let target_idx = target_raw % node_count;
        if let Some(target_id) = ids.get(target_idx) {
            clear_targets.entry(clear_idx).or_default().push(*target_id);
        }
    }

    let mut applied = Vec::with_capacity(node_count);
    for idx in 0..node_count {
        let Some(id) = ids.get(idx).copied() else {
            continue;
        };
        let is_clear = op_kinds.get(idx).copied().unwrap_or(false);
        let author = [u8::try_from(idx % 251).unwrap_or(0); 32];
        let op = if is_clear {
            let claims = clear_targets.remove(&idx).unwrap_or_default();
            TagOp::Clear { claims }
        } else {
            TagOp::Set {
                subject: node_hash(idx.saturating_add(100), salt),
                name: format!("tag-{idx}"),
                value: if idx % 2 == 0 {
                    Some(format!("val-{idx}"))
                } else {
                    None
                },
            }
        };
        applied.push(Applied { id, author, op });
    }
    (applied, parents)
}

proptest! {
    #[test]
    fn prop_tag_scope_case_insensitive_and_serde_roundtrip(
        mask in any::<u8>(),
        invalid in "[a-zA-Z0-9_-]{1,24}".prop_filter("exclude valid scopes", |s| {
            !s.eq_ignore_ascii_case("shared") && !s.eq_ignore_ascii_case("local")
        }),
    ) {
        let shared_text = apply_case_mask("shared", mask);
        let local_text = apply_case_mask("local", mask);

        let parsed_shared = TagScope::parse(&shared_text)
            .map_err(|err| fail_err("parse shared", err))?;
        let parsed_local = TagScope::parse(&local_text)
            .map_err(|err| fail_err("parse local", err))?;

        prop_assert_eq!(parsed_shared, TagScope::Shared);
        prop_assert_eq!(parsed_local, TagScope::Local);
        prop_assert_eq!(parsed_shared.as_str(), "shared");
        prop_assert_eq!(parsed_local.as_str(), "local");
        prop_assert_eq!(TagScope::default(), TagScope::Shared);

        let json_shared = serde_json::to_string(&TagScope::Shared)
            .map_err(|err| fail_err("serialize shared", err))?;
        let json_local = serde_json::to_string(&TagScope::Local)
            .map_err(|err| fail_err("serialize local", err))?;
        prop_assert_eq!(json_shared.as_str(), "\"shared\"");
        prop_assert_eq!(json_local.as_str(), "\"local\"");

        let back_shared: TagScope = serde_json::from_str(&json_shared)
            .map_err(|err| fail_err("deserialize shared", err))?;
        let back_local: TagScope = serde_json::from_str(&json_local)
            .map_err(|err| fail_err("deserialize local", err))?;
        prop_assert_eq!(back_shared, TagScope::Shared);
        prop_assert_eq!(back_local, TagScope::Local);

        prop_assert!(matches!(TagScope::parse(&invalid), Err(TagError::Field(_))));
    }

    #[test]
    fn prop_local_claim_id_for_deterministic_and_length_prefixed(
        author in prop::array::uniform32(any::<u8>()),
        subject_bytes in prop::array::uniform32(any::<u8>()),
        prefix in "[a-z0-9]{1,12}",
        mid in "[a-z0-9]{1,12}",
        suffix in "[a-z0-9]{1,12}",
    ) {
        let subject = Hash::from_bytes(subject_bytes);

        // Determinism and as_claim projection.
        let id1 = LocalClaim::id_for(&author, &subject, &prefix, Some(&suffix));
        let id2 = LocalClaim::id_for(&author, &subject, &prefix, Some(&suffix));
        prop_assert_eq!(id1, id2);

        let local = LocalClaim {
            id: id1,
            author,
            subject,
            name: prefix.clone(),
            value: Some(suffix.clone()),
        };
        let as_claim = local.as_claim();
        prop_assert_eq!(as_claim.id, id1);
        prop_assert_eq!(as_claim.author, author);
        prop_assert_eq!(as_claim.subject, subject);
        prop_assert_eq!(as_claim.name.clone(), prefix);
        prop_assert_eq!(as_claim.value.clone(), Some(suffix));
        prop_assert_eq!(as_claim.scope, TagScope::Local);

        // None vs Some("") must differ via the presence tag byte.
        let id_none = LocalClaim::id_for(&author, &subject, &mid, None);
        let id_empty = LocalClaim::id_for(&author, &subject, &mid, Some(""));
        prop_assert_ne!(id_none, id_empty);

        // Length-prefixing separates ("a", Some("bc")) from ("ab", Some("c")).
        let left_name = format!("{}{}", as_claim.name, mid);
        let right_val = format!("{}{}", mid, as_claim.value.as_deref().unwrap_or(""));
        let split_a = LocalClaim::id_for(&author, &subject, &as_claim.name, Some(&right_val));
        let split_b = LocalClaim::id_for(&author, &subject, &left_name, as_claim.value.as_deref());
        prop_assert_ne!(split_a, split_b);
    }

    #[test]
    fn prop_check_op_set_boundaries_nfc_and_kind_matching(
        subject_bytes in prop::array::uniform32(any::<u8>()),
        name_len in 1usize..=MAX_NAME_BYTES,
        val_len in 0usize..=MAX_VALUE_BYTES,
        extra_len in 1usize..=32usize,
        bad_kind in "[a-z.]{1,16}".prop_filter("exclude tag kinds", |k| !is_tag_kind(k)),
    ) {
        let subject = Hash::from_bytes(subject_bytes);
        let valid_name = "a".repeat(name_len);
        let valid_val = "b".repeat(val_len);

        prop_assert!(is_tag_kind(SET_KIND));
        prop_assert!(is_tag_kind(CLEAR_KIND));
        prop_assert!(!is_tag_kind(&bad_kind));

        let valid_op = TagOp::Set {
            subject,
            name: valid_name.clone(),
            value: Some(valid_val.clone()),
        };
        prop_assert!(check_op(SET_KIND, &valid_op).is_ok());

        // Kind mismatches must fail with KindMismatch.
        prop_assert_eq!(
            check_op(CLEAR_KIND, &valid_op),
            Err(TagError::KindMismatch {
                kind: CLEAR_KIND.to_owned(),
            })
        );
        prop_assert_eq!(
            check_op(&bad_kind, &valid_op),
            Err(TagError::KindMismatch {
                kind: bad_kind,
            })
        );

        // Empty name, oversize name, oversize value, and NFD text must fail with Field.
        let empty_name_op = TagOp::Set {
            subject,
            name: String::new(),
            value: None,
        };
        prop_assert!(matches!(check_op(SET_KIND, &empty_name_op), Err(TagError::Field(_))));

        let over_name_op = TagOp::Set {
            subject,
            name: "n".repeat(MAX_NAME_BYTES.saturating_add(extra_len)),
            value: None,
        };
        prop_assert!(matches!(check_op(SET_KIND, &over_name_op), Err(TagError::Field(_))));

        let over_val_op = TagOp::Set {
            subject,
            name: valid_name,
            value: Some("v".repeat(MAX_VALUE_BYTES.saturating_add(extra_len))),
        };
        prop_assert!(matches!(check_op(SET_KIND, &over_val_op), Err(TagError::Field(_))));

        let nfd_text = "e\u{0301}";
        prop_assert!(matches!(check_text("name", nfd_text, 1, MAX_NAME_BYTES), Err(TagError::Field(_))));
    }

    #[test]
    fn prop_check_op_clear_bounds_and_duplicate_rejection(
        count in 1usize..=MAX_CLEAR_CLAIMS,
        extra in 1usize..=16usize,
        salt in any::<u8>(),
    ) {
        let distinct_claims: Vec<Hash> = (0..count).map(|i| node_hash(i, salt)).collect();
        let valid_clear = TagOp::Clear {
            claims: distinct_claims.clone(),
        };
        prop_assert!(check_op(CLEAR_KIND, &valid_clear).is_ok());
        prop_assert_eq!(
            check_op(SET_KIND, &valid_clear),
            Err(TagError::KindMismatch {
                kind: SET_KIND.to_owned(),
            })
        );

        // Empty clear rejected.
        let empty_clear = TagOp::Clear { claims: Vec::new() };
        prop_assert!(matches!(check_op(CLEAR_KIND, &empty_clear), Err(TagError::Field(_))));

        // Oversize clear rejected.
        let over_count = MAX_CLEAR_CLAIMS.saturating_add(extra);
        let over_claims: Vec<Hash> = (0..over_count).map(|i| node_hash(i, salt)).collect();
        let over_clear = TagOp::Clear {
            claims: over_claims,
        };
        prop_assert!(matches!(check_op(CLEAR_KIND, &over_clear), Err(TagError::Field(_))));

        // Duplicate claim rejected when within length bound.
        if count < MAX_CLEAR_CLAIMS
            && let Some(first) = distinct_claims.first().copied()
        {
            let mut dup_claims = distinct_claims;
            dup_claims.push(first);
            let dup_clear = TagOp::Clear { claims: dup_claims };
            prop_assert!(matches!(check_op(CLEAR_KIND, &dup_clear), Err(TagError::Field(_))));
        }
    }

    #[test]
    fn prop_causal_past_reflexive_transitive_and_idempotent(
        node_count in 1usize..=14usize,
        salt in any::<u8>(),
        start_indices in prop::collection::vec(0usize..14usize, 0..=5),
        edges in prop::collection::vec((0usize..14usize, 0usize..14usize), 0..=28),
    ) {
        let ids: Vec<Hash> = (0..node_count).map(|i| node_hash(i, salt)).collect();
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        for (u_raw, v_raw) in edges {
            let u = u_raw % node_count;
            let v = v_raw % node_count;
            if let (Some(u_id), Some(v_id)) = (ids.get(u), ids.get(v)) {
                parents.entry(*u_id).or_default().push(*v_id);
            }
        }
        let starts: Vec<Hash> = start_indices
            .into_iter()
            .filter_map(|i| ids.get(i % node_count).copied())
            .collect();

        let past = causal_past(&starts, &parents);

        // Reflexive: every start node is in its own causal past.
        for s in &starts {
            prop_assert!(past.contains(s));
        }
        // Transitive closure: every parent of any node in `past` is also in `past`.
        for node in &past {
            if let Some(ps) = parents.get(node) {
                for p in ps {
                    prop_assert!(past.contains(p));
                }
            }
        }
        // Idempotent: expanding `past` again changes nothing.
        let past_vec: Vec<Hash> = past.iter().copied().collect();
        let past_twice = causal_past(&past_vec, &parents);
        prop_assert_eq!(past_twice, past);
    }

    #[test]
    fn prop_live_and_compacted_agree_sorted_and_permutation_invariant_on_dags(
        node_count in 1usize..=16usize,
        salt in any::<u8>(),
        op_kinds in prop::collection::vec(any::<bool>(), 16),
        edge_pairs in prop::collection::vec((0usize..16usize, 0usize..16usize), 0..=36),
        target_pairs in prop::collection::vec((0usize..16usize, 0usize..16usize), 0..=32),
        rotate_by in 0usize..=16usize,
    ) {
        let (applied, parents) = build_random_graph(
            node_count,
            salt,
            &op_kinds,
            &edge_pairs,
            &target_pairs,
            true,
        );

        let ref_live = live_claims(&applied, &parents);
        let fast_live = compacted_claims(&applied, &parents);
        prop_assert_eq!(&fast_live, &ref_live);

        // Strictly sorted by claim ID bytes and all claims have TagScope::Shared.
        for pair in ref_live.windows(2) {
            if let (Some(left), Some(right)) = (pair.first(), pair.get(1)) {
                prop_assert!(left.id.as_bytes() < right.id.as_bytes());
            }
        }
        for claim in &ref_live {
            prop_assert_eq!(claim.scope, TagScope::Shared);
        }

        // Permutation invariance for distinct event IDs: reversed & rotated inputs match.
        let mut reversed = applied.clone();
        reversed.reverse();
        let shift = rotate_by % reversed.len();
        reversed.rotate_left(shift);

        prop_assert_eq!(live_claims(&reversed, &parents), ref_live.clone());
        prop_assert_eq!(compacted_claims(&reversed, &parents), ref_live);
    }

    #[test]
    fn prop_live_and_compacted_agree_on_cyclic_graphs_and_duplicate_ids(
        node_count in 2usize..=12usize,
        salt in any::<u8>(),
        op_kinds in prop::collection::vec(any::<bool>(), 12),
        edge_pairs in prop::collection::vec((0usize..12usize, 0usize..12usize), 0..=28),
        target_pairs in prop::collection::vec((0usize..12usize, 0usize..12usize), 0..=24),
        dup_idx in 0usize..12usize,
        dup_as_clear in any::<bool>(),
    ) {
        let (mut applied, mut parents) = build_random_graph(
            node_count,
            salt,
            &op_kinds,
            &edge_pairs,
            &target_pairs,
            false,
        );

        // Inject a guaranteed 2-cycle between node 0 and node 1.
        let id0 = node_hash(0, salt);
        let id1 = node_hash(1, salt);
        parents.entry(id0).or_default().push(id1);
        parents.entry(id1).or_default().push(id0);

        // Append a duplicate entry with a different operation or value (last-writer-wins).
        let target_idx = dup_idx % node_count;
        let dup_id = node_hash(target_idx, salt);
        let dup_op = if dup_as_clear {
            TagOp::Clear { claims: vec![id0] }
        } else {
            TagOp::Set {
                subject: node_hash(200, salt),
                name: "overwritten-last".to_owned(),
                value: Some("v2".to_owned()),
            }
        };
        applied.push(Applied {
            id: dup_id,
            author: [99u8; 32],
            op: dup_op,
        });

        let ref_live = live_claims(&applied, &parents);
        let fast_live = compacted_claims(&applied, &parents);
        prop_assert_eq!(&fast_live, &ref_live);

        // At most one claim per event ID.
        let unique_ids: HashSet<Hash> = ref_live.iter().map(|c| c.id).collect();
        prop_assert_eq!(unique_ids.len(), ref_live.len());
    }

    #[test]
    fn prop_causal_clear_removes_claim_while_concurrent_clear_preserves_it(
        hops in 0usize..=5usize,
        salt in any::<u8>(),
        name in "[a-z]{1,16}",
    ) {
        let set_id = node_hash(0, salt);
        let clear_id = node_hash(hops.saturating_add(1), salt);
        let subject = node_hash(250, salt);

        let applied = vec![
            Applied {
                id: set_id,
                author: [1u8; 32],
                op: TagOp::Set {
                    subject,
                    name,
                    value: None,
                },
            },
            Applied {
                id: clear_id,
                author: [2u8; 32],
                op: TagOp::Clear {
                    claims: vec![set_id],
                },
            },
        ];

        // Concurrent case: no parent link from clear_id to set_id -> claim survives.
        let empty_parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        let concurrent_ref = live_claims(&applied, &empty_parents);
        let concurrent_fast = compacted_claims(&applied, &empty_parents);
        prop_assert_eq!(concurrent_ref.len(), 1);
        prop_assert_eq!(concurrent_fast, concurrent_ref);

        // Causal case: chain clear_id -> hop_k -> ... -> set_id -> claim removed.
        let mut chain_parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        for step in 1..=hops.saturating_add(1) {
            let child = node_hash(step, salt);
            let parent = node_hash(step.saturating_sub(1), salt);
            chain_parents.insert(child, vec![parent]);
        }
        let causal_ref = live_claims(&applied, &chain_parents);
        let causal_fast = compacted_claims(&applied, &chain_parents);
        prop_assert!(causal_ref.is_empty());
        prop_assert!(causal_fast.is_empty());
    }
}
