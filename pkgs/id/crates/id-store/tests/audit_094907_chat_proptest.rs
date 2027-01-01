#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::chat` (run 094907).
//!
//! Covers `ChatMessage` validation and JSON roundtrip, `ChatLink` blob hash
//! verification and hint bounds, permutation-invariant and duplicate-idempotent
//! `project`, `SendRate` sliding-window admission, and `visible_history` policy
//! filtering.

use std::collections::HashMap;

use id_store::chat::{
    CHAT_MESSAGE_KIND, ChatError, ChatLink, ChatLinkKind, ChatMessage, ChatRateConfig, ChatRecord,
    MAX_HINT_BYTES, MAX_TEXT_BYTES, SEND_RATE_MAX, SEND_RATE_WINDOW_MS, SendRate,
    causally_follows, is_chat_message_kind, project, visible_history,
};
use id_store::policy::History;
use p2panda_core::Hash;
use proptest::prelude::*;

fn make_record(seed: u8, after: Vec<Hash>, backlink: Option<Hash>, text: &str) -> ChatRecord {
    ChatRecord {
        id: Hash::digest(&[seed]),
        author: [seed; 32],
        after,
        backlink,
        message: ChatMessage::new(text, Vec::new()).unwrap(),
    }
}

proptest! {
    #[test]
    fn prop_chat_message_valid_text_passes_check_and_json_roundtrip(
        text in "[A-Za-z0-9 _.-]{1,128}",
    ) {
        if text.trim().is_empty() {
            prop_assert!(matches!(
                ChatMessage::new(&text, Vec::new()),
                Err(ChatError::Text(_))
            ));
        } else {
            let msg = ChatMessage::new(&text, Vec::new()).unwrap();
            prop_assert_eq!(msg.check(), Ok(()));
            let json = serde_json::to_string(&msg).unwrap();
            let decoded: ChatMessage = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(decoded, msg);
        }
    }

    #[test]
    fn prop_chat_link_verify_blob_and_hint_bounds(
        payload in proptest::collection::vec(any::<u8>(), 1..128),
        flip_idx in any::<usize>(),
        author in any::<[u8; 32]>(),
        hint_len in 0usize..=(MAX_HINT_BYTES + 16),
    ) {
        let hash = Hash::digest(&payload);
        let hint = if hint_len == 0 {
            None
        } else {
            Some("h".repeat(hint_len))
        };
        let link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash,
            author,
            hint,
        };

        prop_assert_eq!(link.holders(), vec![author]);
        if hint_len <= MAX_HINT_BYTES {
            prop_assert_eq!(link.check(), Ok(()));
        } else {
            prop_assert!(matches!(link.check(), Err(ChatError::Hint(_))));
        }

        prop_assert_eq!(link.verify_blob(&payload), Ok(()));
        let mut mutated = payload.clone();
        let idx = flip_idx % mutated.len();
        mutated[idx] ^= 0xFF;
        prop_assert_eq!(link.verify_blob(&mutated), Err(ChatError::Hash));

        let event_link = ChatLink {
            kind: ChatLinkKind::Event,
            hash,
            author,
            hint: None,
        };
        prop_assert_eq!(event_link.verify_blob(&payload), Err(ChatError::NotBlob));
    }

    #[test]
    fn prop_project_is_permutation_invariant_and_deduplicates(
        count in 2usize..=7usize,
        edge_bits in any::<u64>(),
    ) {
        let mut records: Vec<ChatRecord> = Vec::with_capacity(count);
        for i in 0..count {
            let mut after = Vec::new();
            for prev in 0..i {
                let bit = (i * 7 + prev) % 64;
                if ((edge_bits >> bit) & 1) == 1 {
                    after.push(records[prev].id);
                }
            }
            let backlink = if i > 0 && ((edge_bits >> (i % 64)) & 1) == 0 {
                Some(records[i - 1].id)
            } else {
                None
            };
            records.push(make_record((i as u8) + 1, after, backlink, "hello"));
        }

        let baseline = project(records.clone());
        prop_assert_eq!(baseline.len(), count);

        let mut reversed = records.clone();
        reversed.reverse();
        prop_assert_eq!(project(reversed), baseline.clone());

        let mut duplicated = records.clone();
        duplicated.extend(records.iter().cloned());
        prop_assert_eq!(project(duplicated), baseline.clone());

        let pos: HashMap<Hash, usize> = baseline
            .iter()
            .enumerate()
            .map(|(idx, rec)| (rec.id, idx))
            .collect();
        for rec in &baseline {
            let rec_pos = pos[&rec.id];
            for parent in &rec.after {
                if let Some(&parent_pos) = pos.get(parent) {
                    prop_assert!(parent_pos < rec_pos);
                }
            }
            if let Some(backlink) = &rec.backlink
                && let Some(&parent_pos) = pos.get(backlink)
            {
                prop_assert!(parent_pos < rec_pos);
            }
        }
    }

    #[test]
    fn prop_send_rate_sliding_window_enforces_max_and_expiry(
        max in 1usize..=8usize,
        window_ms in 1u64..=1000u64,
        start_ms in 0u64..=100_000u64,
    ) {
        let mut rate = SendRate::new(ChatRateConfig { max, window_ms });
        for _ in 0..max {
            prop_assert!(rate.admit(start_ms));
        }
        prop_assert!(!rate.admit(start_ms + window_ms - 1));
        prop_assert!(rate.admit(start_ms + window_ms));
    }

    #[test]
    fn prop_visible_history_respects_policy_and_causal_join(
        recent_n in 0u32..=10u32,
    ) {
        let e0 = make_record(10, Vec::new(), None, "before");
        let e1 = make_record(11, vec![e0.id], None, "join");
        let e2 = make_record(12, vec![e1.id], None, "after");

        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        parents.insert(e0.id, Vec::new());
        parents.insert(e1.id, vec![e0.id]);
        parents.insert(e2.id, vec![e1.id]);

        prop_assert!(!causally_follows(&e0, &e1.id, &parents));
        prop_assert!(!causally_follows(&e1, &e1.id, &parents));
        prop_assert!(causally_follows(&e2, &e1.id, &parents));
        prop_assert!(causally_follows(&e2, &e0.id, &parents));

        let timeline = project(vec![e2.clone(), e0.clone(), e1.clone()]);
        prop_assert_eq!(
            visible_history(timeline.clone(), &History::Full, Some(&e1.id), &parents).len(),
            3
        );
        for policy in [History::FromJoin, History::Recent(recent_n), History::Causal] {
            let visible = visible_history(timeline.clone(), &policy, Some(&e1.id), &parents);
            prop_assert_eq!(visible, vec![e2.clone()]);
            let without_join = visible_history(timeline.clone(), &policy, None, &parents);
            prop_assert!(without_join.is_empty());
        }
    }
}

#[test]
fn chat_constants_and_oversize_text_rejection() {
    assert!(is_chat_message_kind(CHAT_MESSAGE_KIND));
    assert!(!is_chat_message_kind("chat.message.v0"));
    assert_eq!(SEND_RATE_MAX, 50);
    assert_eq!(SEND_RATE_WINDOW_MS, 10_000);

    let oversize = "a".repeat(MAX_TEXT_BYTES + 1);
    assert!(matches!(
        ChatMessage::new(&oversize, Vec::new()),
        Err(ChatError::Text(_))
    ));
}
