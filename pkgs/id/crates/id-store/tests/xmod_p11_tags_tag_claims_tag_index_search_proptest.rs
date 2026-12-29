//! Cross-module property-based tests for `tags`, `tag_claims`, `tag_index`,
//! and `search` (Phase 11 Part 1, Refs #4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;

use id_store::search::{Term, ValueMatch, search, search_terms};
use id_store::tag_claims::{
    Applied, CLEAR_KIND, Claim, LocalClaim, MAX_NAME_BYTES, SET_KIND, TagOp, TagScope, check_op,
    compacted_claims, live_claims,
};
use id_store::tag_index::TagIndex;
use id_store::tags::{TagValue, parse_search_query};
use p2panda_core::Hash;
use proptest::prelude::*;

proptest! {
    #[test]
    fn tag_value_utf8_truncation_and_search_query_parser_invariants(
        s in "[a-zA-Z0-9 _:-]{0,128}",
        max_len in 0usize..64,
        key in "[a-z0-9_-]{1,20}",
        val in "[a-zA-Z0-9_-]{1,20}",
    ) {
        let tv = TagValue::from(s.as_str());
        prop_assert!(tv.is_utf8());
        prop_assert_eq!(tv.as_str(), Some(s.as_str()));
        let trunc = tv.display_truncated(max_len);
        if s.len() <= max_len {
            prop_assert_eq!(trunc, s);
        } else {
            prop_assert!(trunc.len() <= max_len + 3);
        }

        let q = format!("{key}:{val}");
        let parsed = parse_search_query(&q).unwrap();
        prop_assert_eq!(parsed.len(), 1);
    }

    #[test]
    fn tag_claims_check_op_and_live_claims_with_index_and_search(
        subject_byte in 1u8..200,
        author_byte in 1u8..200,
        name in "[a-z0-9_.-]{1,32}",
        value in "[a-zA-Z0-9_-]{1,32}",
        overlong_extra in 1usize..32,
    ) {
        let subject = Hash::from_bytes([subject_byte; 32]);
        let author = [author_byte; 32];
        let set_id = Hash::from_bytes([210; 32]);
        let clear_id = Hash::from_bytes([211; 32]);

        let set_op = TagOp::Set {
            subject,
            name: name.clone(),
            value: Some(value.clone()),
        };
        prop_assert!(check_op(SET_KIND, &set_op).is_ok());
        prop_assert!(check_op(CLEAR_KIND, &set_op).is_err());

        let overlong_op = TagOp::Set {
            subject,
            name: "a".repeat(MAX_NAME_BYTES + overlong_extra),
            value: None,
        };
        prop_assert!(check_op(SET_KIND, &overlong_op).is_err());

        let applied_set = Applied {
            id: set_id,
            author,
            op: set_op,
        };
        let live = live_claims(std::slice::from_ref(&applied_set), &HashMap::new());
        prop_assert_eq!(live.len(), 1);
        prop_assert_eq!(
            compacted_claims(std::slice::from_ref(&applied_set), &HashMap::new()),
            live.clone()
        );

        let index = TagIndex::new(&live);
        prop_assert_eq!(index.len(), 1);
        prop_assert!(!index.is_empty());
        prop_assert_eq!(index.subject(&subject).len(), 1);
        prop_assert_eq!(index.named(&name).len(), 1);
        prop_assert_eq!(index.author(&author).len(), 1);

        let hits = search(&live, &name, ValueMatch::Exact(&value));
        prop_assert_eq!(hits.len(), 1);
        prop_assert_eq!(hits[0].subject, subject);

        let and_hits = search_terms(
            &live,
            &[
                Term::Name {
                    name: &name,
                    value: ValueMatch::Any,
                },
                Term::Author(author),
            ],
            |_| None,
        );
        prop_assert_eq!(and_hits.len(), 1);

        // Clearing with causal ancestry removes the claim from live_claims.
        let applied_clear = Applied {
            id: clear_id,
            author,
            op: TagOp::Clear {
                claims: vec![set_id],
            },
        };
        let mut parents = HashMap::new();
        parents.insert(clear_id, vec![set_id]);
        let after_clear = live_claims(&[applied_set, applied_clear], &parents);
        prop_assert!(after_clear.is_empty());

        let local_id_1 = LocalClaim::id_for(&author, &subject, &name, Some(&value));
        let local_id_2 = LocalClaim::id_for(&author, &subject, &name, Some(&value));
        prop_assert_eq!(local_id_1, local_id_2);
        let local = LocalClaim {
            id: local_id_1,
            author,
            subject,
            name,
            value: Some(value),
        };
        let c: Claim = local.as_claim();
        prop_assert_eq!(c.scope, TagScope::Local);
    }
}
