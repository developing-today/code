#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit tests for `id_store::chat`.
//!
//! Covers:
//! - `ChatMessage::new` / `ChatMessage::check` bounds (`MAX_TEXT_BYTES`, `MAX_LINKS`,
//!   `MAX_HINT_BYTES`), duplicate-link rejection, and `ChatLink::verify_blob` / `holders`.
//! - `project()` determinism, permutation invariance, duplicate-ID idempotency, and causal
//!   topological ordering over DAGs.
//! - `SendRate::admit` sliding-window admission budget and window-expiry recovery.
//! - `visible_history` and `causally_follows` across `History::Full`, `FromJoin`, `Recent`,
//!   and `Causal`.

use std::collections::HashMap;

use id_core::waiting::AuthorKey;
use id_store::chat::{
    CHAT_MESSAGE_KIND, ChatError, ChatLink, ChatLinkKind, ChatMessage, ChatRateConfig, ChatRecord,
    MAX_HINT_BYTES, MAX_LINKS, MAX_TEXT_BYTES, SendRate, causally_follows, is_chat_message_kind,
    project, visible_history,
};
use id_store::policy::History;
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_author() -> impl Strategy<Value = AuthorKey> {
    any::<[u8; 32]>()
}

fn arb_hash() -> impl Strategy<Value = Hash> {
    any::<[u8; 32]>().prop_map(Hash::from_bytes)
}

fn arb_clean_text() -> impl Strategy<Value = String> {
    prop::string::string_regex("[A-Za-z0-9 ,.!?_-]{1,64}").expect("valid regex")
}

fn arb_link_kind() -> impl Strategy<Value = ChatLinkKind> {
    prop_oneof![
        Just(ChatLinkKind::Blob),
        Just(ChatLinkKind::Event),
        Just(ChatLinkKind::Object),
        Just(ChatLinkKind::Unknown),
    ]
}

fn arb_link() -> impl Strategy<Value = ChatLink> {
    (
        arb_link_kind(),
        arb_hash(),
        arb_author(),
        prop::option::of(arb_clean_text()),
    )
        .prop_map(|(kind, hash, author, hint)| ChatLink {
            kind,
            hash,
            author,
            hint,
        })
}

proptest! {
    #[test]
    fn chat_message_validation_enforces_text_links_and_hint_limits(
        text in arb_clean_text(),
        links in prop::collection::vec(arb_link(), 0..=MAX_LINKS),
        over_hint_len in (MAX_HINT_BYTES + 1)..=(MAX_HINT_BYTES + 32),
    ) {
        prop_assert!(is_chat_message_kind(CHAT_MESSAGE_KIND));

        // Deduplicate links so valid construction succeeds.
        let mut unique_links: Vec<ChatLink> = Vec::new();
        for link in links {
            if !unique_links.contains(&link) {
                unique_links.push(link);
            }
        }
        if text.trim().is_empty() {
            prop_assert!(matches!(
                ChatMessage::new(&text, unique_links.clone()),
                Err(ChatError::Text(_))
            ));
        } else {
            let msg = ChatMessage::new(&text, unique_links.clone()).expect("valid message builds");
            prop_assert!(msg.check().is_ok());
        }

        // Duplicate link must be rejected on admitted text, even when this
        // iteration generated blank text and tested the separate refusal.
        let valid_text = if text.trim().is_empty() { "fixture" } else { &text };
        if let Some(first) = unique_links.first().cloned() {
            let mut dup = unique_links.clone();
            if dup.len() < MAX_LINKS {
                dup.push(first);
                let err = ChatMessage::new(valid_text, dup).expect_err("duplicate link must fail");
                prop_assert!(matches!(err, ChatError::Links(_)));
            }
        }

        // Empty text and oversized text must fail with ChatError::Text.
        prop_assert!(matches!(ChatMessage::new("", Vec::new()), Err(ChatError::Text(_))));
        let too_long = "a".repeat(MAX_TEXT_BYTES + 1);
        prop_assert!(matches!(ChatMessage::new(&too_long, Vec::new()), Err(ChatError::Text(_))));

        // Oversized hint must fail with ChatError::Hint.
        let bad_link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: Hash::digest(b"x"),
            author: [1_u8; 32],
            hint: Some("h".repeat(over_hint_len)),
        };
        prop_assert!(matches!(bad_link.check(), Err(ChatError::Hint(_))));
    }

    #[test]
    fn verify_blob_checks_kind_and_digest_and_holders_returns_author(
        payload in prop::collection::vec(any::<u8>(), 0..128),
        author in arb_author(),
        kind in arb_link_kind(),
    ) {
        let digest = Hash::digest(&payload);
        let link = ChatLink {
            kind,
            hash: digest,
            author,
            hint: None,
        };
        prop_assert_eq!(link.holders(), vec![author]);
        match kind {
            ChatLinkKind::Blob => {
                prop_assert_eq!(link.verify_blob(&payload), Ok(()));
                let mut wrong = payload;
                wrong.push(0xFF);
                prop_assert_eq!(link.verify_blob(&wrong), Err(ChatError::Hash));
            }
            _ => {
                prop_assert_eq!(link.verify_blob(&payload), Err(ChatError::NotBlob));
            }
        }
    }

    #[test]
    fn project_is_permutation_and_duplicate_invariant_and_respects_dag_edges(
        count in 2_usize..10,
        parent_mask in prop::collection::vec(any::<u16>(), 2..10),
    ) {
        let n = count.min(parent_mask.len());
        let mut records: Vec<ChatRecord> = Vec::with_capacity(n);
        for i in 0..n {
            let id = Hash::digest(&[u8::try_from(i).unwrap(), 0x5A]);
            let mut after = Vec::new();
            for j in 0..i {
                if (parent_mask[i] & (1_u16 << (j % 16))) != 0 {
                    after.push(records[j].id);
                }
            }
            records.push(ChatRecord {
                id,
                author: [u8::try_from(i).unwrap(); 32],
                after,
                backlink: None,
                message: ChatMessage::new("hi", Vec::new()).unwrap(),
            });
        }

        let proj_fwd = project(records.clone());
        let mut rev_dup = records.clone();
        rev_dup.reverse();
        rev_dup.push(records[0].clone());
        let proj_rev_dup = project(rev_dup);

        prop_assert_eq!(proj_fwd.len(), n);
        prop_assert_eq!(proj_fwd.clone(), proj_rev_dup);

        // Every parent in the set must appear strictly before its child.
        let pos: HashMap<Hash, usize> = proj_fwd
            .iter()
            .enumerate()
            .map(|(idx, r)| (r.id, idx))
            .collect();
        for rec in &proj_fwd {
            let child_idx = pos[&rec.id];
            for parent in &rec.after {
                if let Some(&parent_idx) = pos.get(parent) {
                    prop_assert!(parent_idx < child_idx);
                }
            }
        }
    }

    #[test]
    fn send_rate_enforces_burst_limit_and_recovers_after_window(
        max in 1_usize..12,
        window_ms in 10_u64..1_000,
        start_ms in 0_u64..100_000,
    ) {
        let mut rate = SendRate::new(ChatRateConfig { max, window_ms });
        for _ in 0..max {
            prop_assert!(rate.admit(start_ms));
        }
        // Next send inside the same window is refused.
        prop_assert!(!rate.admit(start_ms));
        prop_assert!(!rate.admit(start_ms.saturating_add(window_ms - 1)));
        // Once a full window has elapsed, sending is admitted again.
        prop_assert!(rate.admit(start_ms.saturating_add(window_ms)));
    }

    #[test]
    fn visible_history_enforces_full_and_from_join_policies(
        pre_count in 1_usize..4,
        post_count in 1_usize..4,
    ) {
        let mut timeline = Vec::new();
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();

        for i in 0..pre_count {
            let id = Hash::digest(&[0x10, u8::try_from(i).unwrap()]);
            timeline.push(ChatRecord {
                id,
                author: [1_u8; 32],
                after: Vec::new(),
                backlink: None,
                message: ChatMessage::new("before", Vec::new()).unwrap(),
            });
            parents.insert(id, Vec::new());
        }

        let join_id = Hash::digest(b"member-join");
        parents.insert(join_id, Vec::new());

        let mut prev = join_id;
        for i in 0..post_count {
            let id = Hash::digest(&[0x20, u8::try_from(i).unwrap()]);
            let rec = ChatRecord {
                id,
                author: [2_u8; 32],
                after: vec![prev],
                backlink: None,
                message: ChatMessage::new("after", Vec::new()).unwrap(),
            };
            prop_assert!(causally_follows(&rec, &join_id, &parents));
            prop_assert!(!causally_follows(&rec, &id, &parents));
            parents.insert(id, vec![prev]);
            timeline.push(rec);
            prev = id;
        }

        let full = visible_history(timeline.clone(), &History::Full, Some(&join_id), &parents);
        prop_assert_eq!(full.len(), pre_count + post_count);

        let no_join = visible_history(timeline.clone(), &History::FromJoin, None, &parents);
        prop_assert!(no_join.is_empty());

        let from_join =
            visible_history(timeline.clone(), &History::FromJoin, Some(&join_id), &parents);
        prop_assert_eq!(from_join.len(), post_count);

        let causal = visible_history(timeline, &History::Causal, Some(&join_id), &parents);
        prop_assert_eq!(causal, from_join);
    }
}
