//! Cross-module property-based tests for `tags`, `tag_claims`,
//! `tag_index`, and `search` (Refs #4405).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use id_store::search::{Term, ValueMatch, search, search_terms};
use id_store::tag_claims::{
    CLEAR_KIND, Claim, LocalClaim, MAX_NAME_BYTES, SET_KIND, TagOp, TagScope, check_op, check_text,
    is_tag_kind,
};
use id_store::tag_index::TagIndex;
use id_store::tags::{SearchTerm, TagValue, parse_search_query};
use p2panda_core::Hash;
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_tag_claims_validation_and_local_claim_id_determinism(
        name in "[a-z][a-z0-9_-]{0,24}",
        val in prop::option::of("[a-zA-Z0-9 _-]{1,32}"),
        author in any::<[u8; 32]>(),
        subj_seed in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let subject = Hash::digest(&subj_seed);
        let op = TagOp::Set {
            subject,
            name: name.clone(),
            value: val.clone(),
        };

        prop_assert!(is_tag_kind(SET_KIND));
        prop_assert!(is_tag_kind(CLEAR_KIND));
        prop_assert!(check_op(SET_KIND, &op).is_ok());
        prop_assert!(check_op(CLEAR_KIND, &op).is_err());
        prop_assert!(check_text("name", &name, 1, MAX_NAME_BYTES).is_ok());

        let id1 = LocalClaim::id_for(&author, &subject, &name, val.as_deref());
        let id2 = LocalClaim::id_for(&author, &subject, &name, val.as_deref());
        prop_assert_eq!(id1, id2);

        prop_assert_eq!(TagScope::parse(TagScope::Shared.as_str()).unwrap(), TagScope::Shared);
        prop_assert_eq!(TagScope::parse(TagScope::Local.as_str()).unwrap(), TagScope::Local);
    }

    #[test]
    fn prop_tag_index_and_search_agree_across_claims(
        tag_name in "[a-z][a-z0-9]{1,8}",
        tag_val in "[a-z][a-z0-9]{1,8}",
        count in 1usize..=6,
    ) {
        let author = [9u8; 32];
        let mut claims = Vec::with_capacity(count);
        for idx in 0..count {
            let subject = Hash::digest(format!("subject-{idx}").as_bytes());
            let id = Hash::digest(format!("claim-{idx}").as_bytes());
            let value = if idx % 2 == 0 {
                Some(tag_val.clone())
            } else {
                None
            };
            claims.push(Claim {
                id,
                author,
                subject,
                name: tag_name.clone(),
                value,
                scope: TagScope::Shared,
            });
        }

        let index = TagIndex::new(&claims);
        prop_assert_eq!(index.len(), count);
        prop_assert!(!index.is_empty());
        prop_assert_eq!(index.named(&tag_name).len(), count);
        prop_assert_eq!(index.author(&author).len(), count);
        prop_assert_eq!(index.author_name(&author, &tag_name).len(), count);

        let hits_any = search(&claims, &tag_name, ValueMatch::Any);
        prop_assert_eq!(hits_any.len(), count);

        let expected_exact = claims
            .iter()
            .filter(|c| c.value.as_deref() == Some(tag_val.as_str()))
            .count();
        let hits_exact = search(&claims, &tag_name, ValueMatch::Exact(&tag_val));
        prop_assert_eq!(hits_exact.len(), expected_exact);
        prop_assert_eq!(index.value_name(Some(&tag_val), &tag_name).len(), expected_exact);

        let expected_bare = count - expected_exact;
        let hits_bare = search(&claims, &tag_name, ValueMatch::Bare);
        prop_assert_eq!(hits_bare.len(), expected_bare);
        prop_assert_eq!(index.value_name(None, &tag_name).len(), expected_bare);

        let term_hits = search_terms(
            &claims,
            &[
                Term::Name {
                    name: &tag_name,
                    value: ValueMatch::Exact(&tag_val),
                },
                Term::Author(author),
            ],
            |_| None,
        );
        prop_assert_eq!(term_hits.len(), expected_exact);
    }

    #[test]
    fn prop_tag_value_display_and_search_query_parser(
        key in "[a-z][a-z0-9]{1,10}",
        val in "[a-z][a-z0-9]{1,10}",
        text in "[a-zA-Z0-9]{1,40}",
        max_len in 1usize..=20,
    ) {
        let tv = TagValue::from_string(text.clone());
        prop_assert!(tv.is_utf8());
        prop_assert_eq!(tv.as_str(), Some(text.as_str()));
        let shown = tv.display_truncated(max_len);
        if text.len() <= max_len {
            prop_assert_eq!(shown, text);
        } else {
            prop_assert!(shown.ends_with("..."));
        }

        let query = format!("{key}:{val} {key}: :{val}");
        let parsed = parse_search_query(&query).unwrap();
        prop_assert_eq!(
            parsed,
            vec![
                SearchTerm::KeyValue(key.clone(), val.clone()),
                SearchTerm::KeyOnly(key),
                SearchTerm::ValueOnly(val),
            ]
        );
    }
}
