//! Pass-4 property-based audit tests for `id_store::tag_claims`
//! (Refs #182, #184, #6709).
//!
//! Validates:
//! - Exact equivalence of `live_claims` and `compacted_claims` across arbitrary
//!   observed-remove DAGs AND cyclic `parents` graphs (verifying the #6709
//!   cycle-detection fallback), plus OR-set semantics (clears only remove
//!   claims in their `causal_past`, leaving concurrent sets intact).
//! - `TagScope::parse` round-trips, `LocalClaim::id_for` determinism, and
//!   `check_op` enforcement of `SET_KIND`/`CLEAR_KIND`, `MAX_NAME_BYTES`,
//!   `MAX_VALUE_BYTES`, `MAX_CLEAR_CLAIMS`, and duplicate-clear rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;

use id_core::waiting::AuthorKey;
use id_store::tag_claims::{
    Applied, CLEAR_KIND, LocalClaim, MAX_CLEAR_CLAIMS, MAX_NAME_BYTES, MAX_VALUE_BYTES, SET_KIND,
    TagError, TagOp, TagScope, causal_past, check_op, compacted_claims, is_tag_kind, live_claims,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_u32(n: u32) -> Hash {
    Hash::digest(n.to_le_bytes())
}

fn author_u8(b: u8) -> AuthorKey {
    [b; 32]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `live_claims` and `compacted_claims` must produce identical live claim
    /// sets on arbitrary DAGs and on cyclic parent graphs (#6709 fallback),
    /// and a clear must only remove claims present in its `causal_past`.
    #[test]
    fn prop_live_claims_equals_compacted_claims_on_arbitrary_dags_and_cycles(
        set_count in 2usize..=8usize,
        clear_sees_mask in any::<u8>(),
        inject_cycle in any::<bool>(),
    ) {
        let subject = hash_u32(999);
        let mut applied = Vec::new();
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        let mut set_ids = Vec::with_capacity(set_count);

        for i in 0..set_count {
            let id = hash_u32(10 + i as u32);
            set_ids.push(id);
            applied.push(Applied {
                id,
                author: author_u8((i as u8) + 1),
                op: TagOp::Set {
                    subject,
                    name: format!("tag-{i}"),
                    value: (i % 2 == 0).then(|| format!("val-{i}")),
                },
            });
            // Chain even nodes on prior node to exercise transitive past.
            if i > 0 && i % 2 == 0 {
                parents.insert(id, vec![set_ids[i - 1]]);
            }
        }

        // Clear names ALL set_ids, but only observes those selected by clear_sees_mask.
        let clear_id = hash_u32(500);
        let direct_parents: Vec<Hash> = set_ids
            .iter()
            .enumerate()
            .filter(|(i, _)| (clear_sees_mask & (1u8 << (i % 8))) != 0)
            .map(|(_, h)| *h)
            .collect();
        parents.insert(clear_id, direct_parents);
        applied.push(Applied {
            id: clear_id,
            author: author_u8(99),
            op: TagOp::Clear {
                claims: set_ids.clone(),
            },
        });

        // Optionally inject a cycle between set_ids[0] and set_ids[1] (#6709).
        if inject_cycle {
            parents.entry(set_ids[0]).or_default().push(set_ids[1]);
            parents.entry(set_ids[1]).or_default().push(set_ids[0]);
        }

        let live = live_claims(&applied, &parents);
        let compacted = compacted_claims(&applied, &parents);
        assert_eq!(live, compacted);

        // Every surviving claim must NOT be in clear_id's causal_past.
        let seen_by_clear = causal_past(&[clear_id], &parents);
        let live_ids: Vec<Hash> = live.iter().map(|c| c.id).collect();
        for sid in &set_ids {
            assert_eq!(live_ids.contains(sid), !seen_by_clear.contains(sid));
        }
    }

    /// `TagScope::parse`, `LocalClaim::id_for`, and `check_op` must enforce
    /// scope tokens, deterministic local IDs, kind matching, and field bounds.
    #[test]
    fn prop_check_op_bounds_scope_parse_and_local_claim_id_determinism(
        name_len in 1usize..=MAX_NAME_BYTES,
        val_len in 0usize..=MAX_VALUE_BYTES,
        extra in 1usize..=16usize,
        author_byte in any::<u8>(),
    ) {
        assert!(is_tag_kind(SET_KIND));
        assert!(is_tag_kind(CLEAR_KIND));
        assert!(!is_tag_kind("note.create"));

        assert_eq!(TagScope::parse("SHARED").unwrap(), TagScope::Shared);
        assert_eq!(TagScope::parse("Local").unwrap(), TagScope::Local);
        assert_eq!(TagScope::Shared.as_str(), "shared");
        assert_eq!(TagScope::Local.as_str(), "local");
        assert!(matches!(TagScope::parse("global"), Err(TagError::Field(_))));

        let subject = hash_u32(42);
        let valid_name = "n".repeat(name_len);
        let valid_val = "v".repeat(val_len);
        let set_op = TagOp::Set {
            subject,
            name: valid_name.clone(),
            value: Some(valid_val.clone()),
        };
        assert!(check_op(SET_KIND, &set_op).is_ok());
        assert!(matches!(
            check_op(CLEAR_KIND, &set_op),
            Err(TagError::KindMismatch { .. })
        ));

        // Oversized name and value rejected.
        let big_name_op = TagOp::Set {
            subject,
            name: "n".repeat(MAX_NAME_BYTES + extra),
            value: None,
        };
        assert!(matches!(check_op(SET_KIND, &big_name_op), Err(TagError::Field(_))));

        let big_val_op = TagOp::Set {
            subject,
            name: "ok".to_owned(),
            value: Some("v".repeat(MAX_VALUE_BYTES + extra)),
        };
        assert!(matches!(check_op(SET_KIND, &big_val_op), Err(TagError::Field(_))));

        // Empty clear, duplicate clear, and > MAX_CLEAR_CLAIMS rejected.
        assert!(matches!(
            check_op(CLEAR_KIND, &TagOp::Clear { claims: Vec::new() }),
            Err(TagError::Field(_))
        ));
        assert!(matches!(
            check_op(
                CLEAR_KIND,
                &TagOp::Clear {
                    claims: vec![subject, subject],
                }
            ),
            Err(TagError::Field(_))
        ));
        let too_many: Vec<Hash> = (0..=(MAX_CLEAR_CLAIMS as u32)).map(hash_u32).collect();
        assert!(matches!(
            check_op(CLEAR_KIND, &TagOp::Clear { claims: too_many }),
            Err(TagError::Field(_))
        ));

        // LocalClaim deterministic ID & scope.
        let auth = author_u8(author_byte);
        let id1 = LocalClaim::id_for(&auth, &subject, &valid_name, Some(&valid_val));
        let id2 = LocalClaim::id_for(&auth, &subject, &valid_name, Some(&valid_val));
        assert_eq!(id1, id2);
        let lc = LocalClaim {
            id: id1,
            author: auth,
            subject,
            name: valid_name,
            value: Some(valid_val),
        };
        assert_eq!(lc.as_claim().scope, TagScope::Local);
    }
}
