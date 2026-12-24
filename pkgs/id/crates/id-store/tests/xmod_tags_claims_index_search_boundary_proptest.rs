//! Cross-module boundary and adversarial property-based tests for `tags`,
//! `tag_claims`, `tag_index`, and `search` (Refs #4405).
//!
//! Focuses on boundary limits, length-prefixed local claim ID separation,
//! DAG/cycle/duplicate-ID agreement between `live_claims` and `compacted_claims`,
//! NUL-byte and empty-value prefix isolation in `TagIndex`, `subject_kind`
//! memoization and term-order invariance in `search_terms`, and UTF-8 boundary
//! safety in `TagValue::display_truncated` plus `TagEvent` serde tagging.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

use id_store::search::{Term, ValueMatch, search, search_terms};
use id_store::tag_claims::{
    Applied, CLEAR_KIND, Claim, LocalClaim, MAX_CLEAR_CLAIMS, MAX_NAME_BYTES, MAX_VALUE_BYTES,
    SET_KIND, TagError, TagOp, TagScope, causal_past, check_op, check_text, compacted_claims,
    is_tag_kind, live_claims,
};
use id_store::tag_index::TagIndex;
use id_store::tags::{TAG_DISPLAY_MAX_BYTES, TagEvent, TagValue};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_from_u16(seed: u16) -> Hash {
    Hash::digest(&seed.to_le_bytes())
}

fn author_from_u8(seed: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = seed;
    out[31] = seed.wrapping_mul(37).wrapping_add(11);
    out
}

proptest! {
    #[test]
    fn prop_tag_claims_check_op_boundaries_scope_parse_and_local_id_separation(
        prefix in "[a-z]{1,8}",
        mid in "[a-z]{1,8}",
        suffix in "[a-z]{1,8}",
        author_seed in any::<u8>(),
        subject_seed in any::<u16>(),
        extra_kind in "[a-z]{1,6}\\.[a-z]{1,6}",
    ) {
        let author = author_from_u8(author_seed);
        let subject = hash_from_u16(subject_seed);

        // Exact boundary validation for check_text / check_op.
        let max_name = "n".repeat(MAX_NAME_BYTES);
        let over_name = "n".repeat(MAX_NAME_BYTES + 1);
        let max_val = "v".repeat(MAX_VALUE_BYTES);
        let over_val = "v".repeat(MAX_VALUE_BYTES + 1);

        prop_assert!(check_text("name", &max_name, 1, MAX_NAME_BYTES).is_ok());
        prop_assert!(check_text("name", &over_name, 1, MAX_NAME_BYTES).is_err());
        prop_assert!(check_text("name", "", 1, MAX_NAME_BYTES).is_err());
        prop_assert!(check_text("value", &max_val, 0, MAX_VALUE_BYTES).is_ok());
        prop_assert!(check_text("value", &over_val, 0, MAX_VALUE_BYTES).is_err());

        let valid_set = TagOp::Set {
            subject,
            name: max_name,
            value: Some(max_val),
        };
        prop_assert!(check_op(SET_KIND, &valid_set).is_ok());
        prop_assert!(matches!(
            check_op(CLEAR_KIND, &valid_set),
            Err(TagError::KindMismatch { .. })
        ));

        let empty_clear = TagOp::Clear { claims: Vec::new() };
        prop_assert!(check_op(CLEAR_KIND, &empty_clear).is_err());

        let dup_hash = hash_from_u16(subject_seed.wrapping_add(1));
        let dup_clear = TagOp::Clear {
            claims: vec![dup_hash, dup_hash],
        };
        prop_assert!(check_op(CLEAR_KIND, &dup_clear).is_err());

        let over_clear_claims: Vec<Hash> = (0..=MAX_CLEAR_CLAIMS)
            .map(|idx| Hash::digest(&(idx as u64).to_le_bytes()))
            .collect();
        let over_clear = TagOp::Clear {
            claims: over_clear_claims,
        };
        prop_assert!(check_op(CLEAR_KIND, &over_clear).is_err());

        // TagScope::parse case-insensitivity and invalid rejection.
        prop_assert_eq!(TagScope::parse("shared").ok(), Some(TagScope::Shared));
        prop_assert_eq!(TagScope::parse("SHARED").ok(), Some(TagScope::Shared));
        prop_assert_eq!(TagScope::parse("Local").ok(), Some(TagScope::Local));
        prop_assert_eq!(TagScope::parse("LOCAL").ok(), Some(TagScope::Local));
        prop_assert!(TagScope::parse("unknown-scope").is_err());

        // is_tag_kind exact match.
        prop_assert!(is_tag_kind(SET_KIND));
        prop_assert!(is_tag_kind(CLEAR_KIND));
        if extra_kind != SET_KIND && extra_kind != CLEAR_KIND {
            prop_assert!(!is_tag_kind(&extra_kind));
        }

        // LocalClaim::id_for length-prefix separation:
        // (prefix, Some(mid + suffix)) vs (prefix + mid, Some(suffix)) must not collide.
        let mut left_val = mid.clone();
        left_val.push_str(&suffix);
        let mut right_name = prefix.clone();
        right_name.push_str(&mid);

        let id_left = LocalClaim::id_for(&author, &subject, &prefix, Some(&left_val));
        let id_right = LocalClaim::id_for(&author, &subject, &right_name, Some(&suffix));
        prop_assert_ne!(id_left, id_right);

        // Bare None value vs Some("") must produce distinct IDs.
        let id_bare = LocalClaim::id_for(&author, &subject, &prefix, None);
        let id_empty = LocalClaim::id_for(&author, &subject, &prefix, Some(""));
        prop_assert_ne!(id_bare, id_empty);

        let local = LocalClaim {
            id: id_bare,
            author,
            subject,
            name: prefix,
            value: None,
        };
        let as_claim = local.as_claim();
        prop_assert_eq!(as_claim.scope, TagScope::Local);
        prop_assert_eq!(as_claim.id, id_bare);
    }

    #[test]
    fn prop_tag_claims_live_vs_compacted_agreement_on_dags_cycles_and_duplicate_ids(
        ops in prop::collection::vec(
            (
                any::<bool>(),
                0u8..4,
                0u16..4,
                "[a-z]{1,6}",
                prop::option::of("[a-z]{0,6}"),
                prop::collection::vec(0usize..12, 0..3),
            ),
            1..14,
        ),
        inject_cycle in any::<bool>(),
        inject_dup in any::<bool>(),
    ) {
        let mut applied: Vec<Applied> = Vec::with_capacity(ops.len() + 1);
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        let mut ids: Vec<Hash> = Vec::with_capacity(ops.len());

        for (idx, (is_clear, author_idx, subj_idx, name, value, parent_picks)) in
            ops.into_iter().enumerate()
        {
            let id = hash_from_u16((idx as u16).wrapping_add(100));
            let author = author_from_u8(author_idx);
            let subject = hash_from_u16(subj_idx);

            let mut p_list: Vec<Hash> = Vec::new();
            for pick in parent_picks {
                if !ids.is_empty() {
                    let target = ids[pick % ids.len()];
                    if !p_list.contains(&target) {
                        p_list.push(target);
                    }
                }
            }

            let op = if is_clear && !ids.is_empty() {
                let clear_target = ids[idx % ids.len()];
                TagOp::Clear {
                    claims: vec![clear_target],
                }
            } else {
                TagOp::Set {
                    subject,
                    name,
                    value,
                }
            };

            parents.insert(id, p_list);
            ids.push(id);
            applied.push(Applied { id, author, op });
        }

        // Optional duplicate event ID (last-entry-wins contract, #4359).
        if inject_dup && !ids.is_empty() {
            let dup_id = ids[0];
            applied.push(Applied {
                id: dup_id,
                author: author_from_u8(9),
                op: TagOp::Set {
                    subject: hash_from_u16(99),
                    name: String::from("dup"),
                    value: Some(String::from("override")),
                },
            });
        }

        // Optional cycle in parents (fallback contract, #6709).
        if inject_cycle && ids.len() >= 2 {
            let first = ids[0];
            let last = ids[ids.len() - 1];
            parents.entry(first).or_default().push(last);
        }

        let reference = live_claims(&applied, &parents);
        let compacted = compacted_claims(&applied, &parents);
        prop_assert_eq!(reference, compacted);

        // causal_past always includes the start node itself.
        if let Some(&first_id) = ids.first() {
            let past = causal_past(&[first_id], &parents);
            prop_assert!(past.contains(&first_id));
        }
    }

    #[test]
    fn prop_tag_index_alpha_omega_author_prefix_isolation_with_nul_bytes(
        raw in prop::collection::vec(
            (
                0u16..3,
                0u8..3,
                prop_oneof![
                    Just(String::from("a")),
                    Just(String::from("ab")),
                    Just(String::from("a\0b")),
                    Just(String::from("status")),
                ],
                prop_oneof![
                    Just(None),
                    Just(Some(String::new())),
                    Just(Some(String::from("x"))),
                    Just(Some(String::from("x\0y"))),
                ],
                any::<bool>(),
            ),
            0..18,
        ),
    ) {
        let claims: Vec<Claim> = raw
            .into_iter()
            .enumerate()
            .map(|(idx, (subj_idx, auth_idx, name, value, is_local))| Claim {
                id: hash_from_u16((idx as u16).wrapping_add(500)),
                author: author_from_u8(auth_idx),
                subject: hash_from_u16(subj_idx),
                name,
                value,
                scope: if is_local {
                    TagScope::Local
                } else {
                    TagScope::Shared
                },
            })
            .collect();

        let index = TagIndex::new(&claims);
        prop_assert_eq!(index.len(), claims.len());
        prop_assert_eq!(index.is_empty(), claims.is_empty());

        // Whole-field isolation for names including NUL-separated prefixes.
        for probe in ["a", "ab", "a\0b", "status"] {
            let entries = index.named(probe);
            let expected_count = claims.iter().filter(|c| c.name == probe).count();
            prop_assert_eq!(entries.len(), expected_count);
            for entry in entries {
                prop_assert_eq!(entry.name, probe);
            }
        }

        // Bare None values must never collide with Some("").
        let bare_entries = index.value(None);
        let empty_entries = index.value(Some(""));
        prop_assert_eq!(
            bare_entries.len(),
            claims.iter().filter(|c| c.value.is_none()).count()
        );
        prop_assert_eq!(
            empty_entries.len(),
            claims.iter().filter(|c| c.value.as_deref() == Some("")).count()
        );
        for entry in bare_entries {
            prop_assert!(entry.value.is_none());
        }
        for entry in empty_entries {
            prop_assert_eq!(entry.value.as_deref(), Some(""));
        }

        // Alpha, Omega, and Author index parity for every claim present.
        for claim in &claims {
            let by_alpha: BTreeSet<[u8; 32]> = index
                .subject_name_value(&claim.subject, &claim.name, claim.value.as_deref())
                .into_iter()
                .map(|e| *e.claim.as_bytes())
                .collect();
            let by_omega: BTreeSet<[u8; 32]> = index
                .value_name_subject(claim.value.as_deref(), &claim.name, &claim.subject)
                .into_iter()
                .map(|e| *e.claim.as_bytes())
                .collect();
            prop_assert_eq!(&by_alpha, &by_omega);
            prop_assert!(by_alpha.contains(claim.claim_id_bytes_helper()));

            let by_author: BTreeSet<[u8; 32]> = index
                .author_name_value(&claim.author, &claim.name, claim.value.as_deref())
                .into_iter()
                .map(|e| *e.claim.as_bytes())
                .collect();
            prop_assert!(by_author.contains(claim.id.as_bytes()));
        }
    }

    #[test]
    fn prop_search_terms_and_intersection_memoization_and_order_invariance(
        raw in prop::collection::vec(
            (
                0u16..5,
                0u8..3,
                prop_oneof![
                    Just(String::from("env")),
                    Just(String::from("tier")),
                    Just(String::from("flag")),
                ],
                prop_oneof![
                    Just(None),
                    Just(Some(String::from("prod"))),
                    Just(Some(String::from("dev"))),
                ],
            ),
            1..16,
        ),
        q_name in prop_oneof![
            Just(String::from("env")),
            Just(String::from("tier")),
            Just(String::from("flag")),
        ],
        q_author_seed in 0u8..3,
        q_kind in prop_oneof![Just(String::from("note")), Just(String::from("doc"))],
    ) {
        let claims: Vec<Claim> = raw
            .into_iter()
            .enumerate()
            .map(|(idx, (subj_idx, auth_idx, name, value))| Claim {
                id: hash_from_u16((idx as u16).wrapping_add(900)),
                author: author_from_u8(auth_idx),
                subject: hash_from_u16(subj_idx),
                name,
                value,
                scope: TagScope::Shared,
            })
            .collect();

        // Single-term search parity with search_terms.
        for vm in [ValueMatch::Any, ValueMatch::Bare, ValueMatch::Exact("prod")] {
            let direct = search(&claims, &q_name, vm);
            let via_terms = search_terms(
                &claims,
                &[Term::Name {
                    name: &q_name,
                    value: vm,
                }],
                |_| None,
            );
            prop_assert_eq!(direct, via_terms);
        }

        // Empty terms matches every distinct subject in claims.
        let all_hits = search_terms(&claims, &[], |_| None);
        let distinct_subjects: BTreeSet<[u8; 32]> =
            claims.iter().map(|c| *c.subject.as_bytes()).collect();
        prop_assert_eq!(all_hits.len(), distinct_subjects.len());

        // Permutation invariance and SubjectKind memoization (at most 1 lookup per subject).
        let q_author = author_from_u8(q_author_seed);
        let forward_terms = [
            Term::Name {
                name: &q_name,
                value: ValueMatch::Any,
            },
            Term::Author(q_author),
            Term::SubjectKind(&q_kind),
            Term::SubjectKind(&q_kind),
        ];
        let reversed_terms = [
            Term::SubjectKind(&q_kind),
            Term::SubjectKind(&q_kind),
            Term::Author(q_author),
            Term::Name {
                name: &q_name,
                value: ValueMatch::Any,
            },
        ];

        let lookup_counts: RefCell<HashMap<[u8; 32], usize>> = RefCell::new(HashMap::new());
        let kind_fn = |subject: &Hash| -> Option<String> {
            let mut counts = lookup_counts.borrow_mut();
            *counts.entry(*subject.as_bytes()).or_insert(0) += 1;
            if subject.as_bytes()[0] % 2 == 0 {
                Some(String::from("note"))
            } else {
                Some(String::from("doc"))
            }
        };

        let hits_fwd = search_terms(&claims, &forward_terms, kind_fn);
        for count in lookup_counts.borrow().values() {
            prop_assert!(*count <= 1);
        }

        let hits_rev = search_terms(&claims, &reversed_terms, |subject| {
            if subject.as_bytes()[0] % 2 == 0 {
                Some(String::from("note"))
            } else {
                Some(String::from("doc"))
            }
        });
        prop_assert_eq!(hits_fwd, hits_rev);
    }

    #[test]
    fn prop_tags_tag_value_utf8_truncation_safety_and_event_serde(
        raw_bytes in prop::collection::vec(any::<u8>(), 0..320),
        utf8_text in "[a-z€😀]{0,80}",
        max_len in 0usize..=TAG_DISPLAY_MAX_BYTES,
        opt_val in prop::option::of("[a-z0-9_-]{0,16}"),
    ) {
        let bin_val = TagValue::from_bytes(raw_bytes.clone());
        prop_assert_eq!(bin_val.as_bytes(), raw_bytes.as_slice());
        prop_assert_eq!(bin_val.is_utf8(), bin_val.as_str().is_some());

        let truncated = bin_val.display_truncated(max_len);
        if raw_bytes.len() <= max_len {
            prop_assert_eq!(truncated, bin_val.display_lossy());
        } else {
            prop_assert!(truncated.ends_with("..."));
        }

        let text_val = TagValue::from_string(utf8_text.clone());
        prop_assert!(text_val.is_utf8());
        prop_assert_eq!(text_val.as_str(), Some(utf8_text.as_str()));
        let text_trunc = text_val.display_truncated(max_len);
        if utf8_text.len() <= max_len {
            prop_assert_eq!(text_trunc, utf8_text);
        } else {
            prop_assert!(text_trunc.ends_with("..."));
            let prefix_len = text_trunc.len().saturating_sub(3);
            prop_assert!(prefix_len <= max_len);
        }

        // TagEvent JSON tagging and skip_serializing_if = "Option::is_none".
        let set_ev = TagEvent::Set {
            ns: String::from("global"),
            subject: String::from("doc-1"),
            key: String::from("env"),
            value: opt_val.clone(),
        };
        let set_json = serde_json::to_value(&set_ev);
        prop_assert!(set_json.is_ok());
        if let Ok(val) = set_json {
            prop_assert_eq!(val.get("type").and_then(|v| v.as_str()), Some("set"));
            prop_assert_eq!(val.get("value").is_some(), opt_val.is_some());
        }

        let del_ev = TagEvent::Del {
            ns: String::from("node"),
            subject: String::from("doc-1"),
            key: String::from("env"),
            value: opt_val.clone(),
        };
        let del_json = serde_json::to_value(&del_ev);
        prop_assert!(del_json.is_ok());
        if let Ok(val) = del_json {
            prop_assert_eq!(val.get("type").and_then(|v| v.as_str()), Some("del"));
            prop_assert_eq!(val.get("value").is_some(), opt_val.is_some());
        }
    }
}

trait ClaimIdBytesExt {
    fn claim_id_bytes_helper(&self) -> &[u8; 32];
}

impl ClaimIdBytesExt for Claim {
    fn claim_id_bytes_helper(&self) -> &[u8; 32] {
        self.id.as_bytes()
    }
}
