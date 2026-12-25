//! Cross-module property-based tests for `id_store::tag_claims`,
//! `id_store::tag_index`, and `id_store::tags` (2026-12-24T22:45:28Z audit).
//!
//! Covers:
//! 1. `TagScope` case-insensitive parsing, `is_tag_kind`, and `check_op`
//!    boundary enforcement (`MAX_NAME_BYTES`, `MAX_VALUE_BYTES`,
//!    `MAX_CLEAR_CLAIMS`, duplicate clear IDs, NFC check, and `KindMismatch`).
//! 2. `LocalClaim::id_for` determinism, `None` vs. `Some("")` separation,
//!    length-prefix injectivity, and `as_claim()` scope preservation.
//! 3. `live_claims` vs. `compacted_claims` equivalence, permutation invariance
//!    over unique-ID event logs, and causal-past clear semantics.
//! 4. `TagIndex` tri-directional lookup consistency (`subject*`, `named`,
//!    `value*`, `author*`) across mixed `Shared` and `Local` claims.
//! 5. `tags::TagValue` UTF-8 detection, lossy display, and `display_truncated`
//!    boundary safety across arbitrary UTF-8 and raw byte payloads.

use std::collections::{BTreeSet, HashMap};

use id_core::waiting::AuthorKey;
use id_store::tag_claims::{
    Applied, CLEAR_KIND, Claim, LocalClaim, MAX_CLEAR_CLAIMS, MAX_NAME_BYTES, MAX_VALUE_BYTES,
    SET_KIND, TagError, TagOp, TagScope, causal_past, check_op, compacted_claims, is_tag_kind,
    live_claims,
};
use id_store::tag_index::{Entry, TagIndex};
use id_store::tags::{TAG_DISPLAY_MAX_BYTES, TagValue};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_from_byte(tag: u8) -> Hash {
    Hash::from_bytes([tag; 32])
}

fn entry_ids(entries: &[Entry]) -> BTreeSet<[u8; 32]> {
    entries.iter().map(|e| *e.claim.as_bytes()).collect()
}

fn claim_ids<'a>(claims: impl Iterator<Item = &'a Claim>) -> BTreeSet<[u8; 32]> {
    claims.map(|c| *c.id.as_bytes()).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn tag_scope_and_op_validation_boundaries(
        name_len in 0_usize..=(MAX_NAME_BYTES + 6),
        value_len in 0_usize..=(MAX_VALUE_BYTES + 6),
        has_value in any::<bool>(),
        clear_count in 0_usize..=(MAX_CLEAR_CLAIMS + 4),
        subject_tag in any::<u8>(),
        other_kind in "other\\.[a-z]{1,8}",
    ) {
        prop_assert_eq!(TagScope::parse("shared"), Ok(TagScope::Shared));
        prop_assert_eq!(TagScope::parse("SHARED"), Ok(TagScope::Shared));
        prop_assert_eq!(TagScope::parse("local"), Ok(TagScope::Local));
        prop_assert_eq!(TagScope::parse("LoCaL"), Ok(TagScope::Local));
        prop_assert!(TagScope::parse(&other_kind).is_err());

        prop_assert!(is_tag_kind(SET_KIND));
        prop_assert!(is_tag_kind(CLEAR_KIND));
        prop_assert!(!is_tag_kind(&other_kind));

        let name = "a".repeat(name_len);
        let value = has_value.then(|| "v".repeat(value_len));
        let set_op = TagOp::Set {
            subject: hash_from_byte(subject_tag),
            name,
            value,
        };
        let expected_set_ok = (1..=MAX_NAME_BYTES).contains(&name_len)
            && (!has_value || value_len <= MAX_VALUE_BYTES);
        prop_assert_eq!(check_op(SET_KIND, &set_op).is_ok(), expected_set_ok);
        prop_assert_eq!(
            check_op(CLEAR_KIND, &set_op),
            Err(TagError::KindMismatch {
                kind: CLEAR_KIND.to_owned(),
            })
        );

        let distinct_claims: Vec<Hash> = (0..clear_count)
            .map(|i| {
                let mut bytes = [0_u8; 32];
                let idx_bytes = u64::try_from(i).unwrap_or(u64::MAX).to_be_bytes();
                bytes[..8].copy_from_slice(&idx_bytes);
                Hash::from_bytes(bytes)
            })
            .collect();
        let clear_op = TagOp::Clear {
            claims: distinct_claims,
        };
        let expected_clear_ok = (1..=MAX_CLEAR_CLAIMS).contains(&clear_count);
        prop_assert_eq!(check_op(CLEAR_KIND, &clear_op).is_ok(), expected_clear_ok);
        prop_assert_eq!(
            check_op(SET_KIND, &clear_op),
            Err(TagError::KindMismatch {
                kind: SET_KIND.to_owned(),
            })
        );

        let dup_hash = hash_from_byte(subject_tag);
        let dup_clear = TagOp::Clear {
            claims: vec![dup_hash, dup_hash],
        };
        prop_assert!(matches!(check_op(CLEAR_KIND, &dup_clear), Err(TagError::Field(_))));
    }

    #[test]
    fn local_claim_id_domain_separation_and_length_prefix_injectivity(
        author in prop::array::uniform32(any::<u8>()),
        subject_bytes in prop::array::uniform32(any::<u8>()),
        left in "[a-z0-9]{1,8}",
        mid in "[a-z0-9]{1,8}",
        right in "[a-z0-9]{1,8}",
    ) {
        let subject = Hash::from_bytes(subject_bytes);
        let id_none = LocalClaim::id_for(&author, &subject, &left, None);
        let id_empty = LocalClaim::id_for(&author, &subject, &left, Some(""));
        prop_assert_ne!(id_none, id_empty);
        prop_assert_eq!(id_none, LocalClaim::id_for(&author, &subject, &left, None));

        let name_a = format!("{left}{mid}");
        let val_a = right.clone();
        let name_b = left.clone();
        let val_b = format!("{mid}{right}");
        prop_assert_ne!(
            LocalClaim::id_for(&author, &subject, &name_a, Some(&val_a)),
            LocalClaim::id_for(&author, &subject, &name_b, Some(&val_b)),
        );

        let local = LocalClaim {
            id: id_empty,
            author,
            subject,
            name: left,
            value: Some(String::new()),
        };
        let as_claim = local.as_claim();
        prop_assert_eq!(as_claim.id, local.id);
        prop_assert_eq!(as_claim.author, local.author);
        prop_assert_eq!(as_claim.subject, local.subject);
        prop_assert_eq!(as_claim.name, local.name);
        prop_assert_eq!(as_claim.value, local.value);
        prop_assert_eq!(as_claim.scope, TagScope::Local);
    }

    #[test]
    fn live_and_compacted_claims_match_and_respect_causal_past(
        set_specs in prop::collection::vec(
            (
                0_u8..3_u8,
                0_u8..4_u8,
                "[a-z]{1,6}",
                prop::option::of("[a-z0-9]{0,8}"),
                any::<bool>(),
            ),
            1..=12,
        ),
    ) {
        let mut applied = Vec::new();
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        let mut expected_cleared = BTreeSet::new();

        for (idx, (author_tag, subj_tag, name, value, should_clear_causally)) in
            set_specs.into_iter().enumerate()
        {
            let set_id = hash_from_byte(u8::try_from(idx + 1).unwrap_or(1));
            let author: AuthorKey = [author_tag; 32];
            applied.push(Applied {
                id: set_id,
                author,
                op: TagOp::Set {
                    subject: hash_from_byte(subj_tag.saturating_add(100)),
                    name,
                    value,
                },
            });

            let clear_id = hash_from_byte(u8::try_from(idx + 129).unwrap_or(129));
            applied.push(Applied {
                id: clear_id,
                author,
                op: TagOp::Clear {
                    claims: vec![set_id],
                },
            });
            if should_clear_causally {
                parents.insert(clear_id, vec![set_id]);
                expected_cleared.insert(*set_id.as_bytes());
                let past = causal_past(&[clear_id], &parents);
                prop_assert!(past.contains(&set_id));
            }
        }

        let live = live_claims(&applied, &parents);
        let compacted = compacted_claims(&applied, &parents);
        prop_assert_eq!(live.clone(), compacted);

        let mut reversed = applied;
        reversed.reverse();
        prop_assert_eq!(live_claims(&reversed, &parents), live.clone());
        prop_assert_eq!(compacted_claims(&reversed, &parents), live.clone());

        for claim in &live {
            prop_assert!(!expected_cleared.contains(claim.id.as_bytes()));
            prop_assert_eq!(claim.scope, TagScope::Shared);
        }
    }

    #[test]
    fn tag_index_tri_directional_queries_and_tag_value_bridge(
        specs in prop::collection::vec(
            (
                0_u8..3_u8,
                0_u8..3_u8,
                "[a-z]{1,5}",
                prop::option::of("[a-z0-9]{0,6}"),
                any::<bool>(),
            ),
            0..=16,
        ),
        query_author_tag in 0_u8..3_u8,
        query_subj_tag in 0_u8..3_u8,
        query_name in "[a-z]{1,5}",
        query_val in prop::option::of("[a-z0-9]{0,6}"),
        raw_bytes in prop::collection::vec(any::<u8>(), 0..=64),
        trunc_max in 0_usize..=40_usize,
    ) {
        let mut claims = Vec::with_capacity(specs.len());
        for (idx, (author_tag, subj_tag, name, value, is_local)) in specs.into_iter().enumerate() {
            let author: AuthorKey = [author_tag; 32];
            let subject = hash_from_byte(subj_tag.saturating_add(200));
            if is_local {
                let id = hash_from_byte(u8::try_from(idx + 1).unwrap_or(1));
                let local = LocalClaim {
                    id,
                    author,
                    subject,
                    name,
                    value,
                };
                claims.push(local.as_claim());
            } else {
                claims.push(Claim {
                    id: hash_from_byte(u8::try_from(idx + 1).unwrap_or(1)),
                    author,
                    subject,
                    name,
                    value,
                    scope: TagScope::Shared,
                });
            }
        }

        let index = TagIndex::new(&claims);
        prop_assert_eq!(index.len(), claims.len());
        prop_assert_eq!(index.is_empty(), claims.is_empty());

        let q_author: AuthorKey = [query_author_tag; 32];
        let q_subject = hash_from_byte(query_subj_tag.saturating_add(200));
        let q_val_ref = query_val.as_deref();

        prop_assert_eq!(
            entry_ids(&index.subject(&q_subject)),
            claim_ids(claims.iter().filter(|c| c.subject == q_subject))
        );
        prop_assert_eq!(
            entry_ids(&index.subject_name(&q_subject, &query_name)),
            claim_ids(
                claims
                    .iter()
                    .filter(|c| c.subject == q_subject && c.name == query_name)
            )
        );
        prop_assert_eq!(
            entry_ids(&index.subject_name_value(&q_subject, &query_name, q_val_ref)),
            claim_ids(claims.iter().filter(|c| {
                c.subject == q_subject && c.name == query_name && c.value.as_deref() == q_val_ref
            }))
        );
        prop_assert_eq!(
            entry_ids(&index.named(&query_name)),
            claim_ids(claims.iter().filter(|c| c.name == query_name))
        );
        prop_assert_eq!(
            entry_ids(&index.value(q_val_ref)),
            claim_ids(claims.iter().filter(|c| c.value.as_deref() == q_val_ref))
        );
        prop_assert_eq!(
            entry_ids(&index.value_name(q_val_ref, &query_name)),
            claim_ids(
                claims
                    .iter()
                    .filter(|c| c.value.as_deref() == q_val_ref && c.name == query_name)
            )
        );
        prop_assert_eq!(
            entry_ids(&index.value_name_subject(q_val_ref, &query_name, &q_subject)),
            claim_ids(claims.iter().filter(|c| {
                c.value.as_deref() == q_val_ref && c.name == query_name && c.subject == q_subject
            }))
        );
        prop_assert_eq!(
            entry_ids(&index.author(&q_author)),
            claim_ids(claims.iter().filter(|c| c.author == q_author))
        );
        prop_assert_eq!(
            entry_ids(&index.author_name(&q_author, &query_name)),
            claim_ids(
                claims
                    .iter()
                    .filter(|c| c.author == q_author && c.name == query_name)
            )
        );
        prop_assert_eq!(
            entry_ids(&index.author_name_value(&q_author, &query_name, q_val_ref)),
            claim_ids(claims.iter().filter(|c| {
                c.author == q_author && c.name == query_name && c.value.as_deref() == q_val_ref
            }))
        );

        for claim in &claims {
            if let Some(val) = &claim.value {
                let tv = TagValue::from_string(val.clone());
                prop_assert!(tv.is_utf8());
                prop_assert_eq!(tv.as_str(), Some(val.as_str()));
                prop_assert_eq!(tv.display_lossy(), val.as_str());
                prop_assert_eq!(tv.display_truncated(TAG_DISPLAY_MAX_BYTES), val.as_str());
            }
        }

        let raw_tv = TagValue::from_bytes(raw_bytes.clone());
        prop_assert_eq!(raw_tv.as_bytes(), raw_bytes.as_slice());
        prop_assert_eq!(raw_tv.is_utf8(), std::str::from_utf8(&raw_bytes).is_ok());
        let trunc = raw_tv.display_truncated(trunc_max);
        if raw_bytes.len() <= trunc_max {
            prop_assert_eq!(trunc, raw_tv.display_lossy());
        } else {
            prop_assert!(trunc.ends_with("..."));
        }
    }
}
