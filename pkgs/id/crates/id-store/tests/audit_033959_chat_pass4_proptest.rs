//! Pass-4 property-based audit tests for `id_store::chat`.
//!
//! Refs #2260, #2261, #3799, #3950, #5872, #6222.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;

use id_store::chat::{
    CHAT_MESSAGE_KIND, ChatError, ChatLink, ChatLinkKind, ChatMessage, ChatRateConfig, ChatRecord,
    MAX_HINT_BYTES, MAX_LINKS, MAX_TEXT_BYTES, SendRate, causally_follows, is_chat_message_kind,
    project, visible_history,
};
use id_store::policy::History;
use p2panda_core::Hash;
use proptest::prelude::*;

fn link_kind_strategy() -> impl Strategy<Value = ChatLinkKind> {
    prop_oneof![
        Just(ChatLinkKind::Blob),
        Just(ChatLinkKind::Event),
        Just(ChatLinkKind::Object),
        Just(ChatLinkKind::Unknown),
    ]
}

fn printable_text() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 .,!?_-]{1,64}"
}

#[test]
fn chat_kind_and_constants_hold() {
    assert!(is_chat_message_kind(CHAT_MESSAGE_KIND));
    assert!(!is_chat_message_kind("document.put"));
    assert_eq!(MAX_TEXT_BYTES, 2_048);
    assert_eq!(MAX_LINKS, 16);
    assert_eq!(MAX_HINT_BYTES, 128);
}

#[test]
fn whitespace_only_text_is_refused_even_with_a_valid_link() {
    let link = ChatLink {
        kind: ChatLinkKind::Blob,
        hash: Hash::digest(b"fixture"),
        author: [7; 32],
        hint: None,
    };
    assert!(link.check().is_ok());
    for text in [" ", "    ", "\t\n"] {
        assert!(matches!(
            ChatMessage::new(text, vec![link.clone()]),
            Err(ChatError::Text(_))
        ));
    }
    let valid = ChatMessage::new("  fixture  ", vec![link.clone()]).unwrap();
    assert_eq!(valid.text, "fixture");
    assert!(matches!(
        ChatMessage::new("fixture", vec![link.clone(), link]),
        Err(ChatError::Links(_))
    ));
}

proptest! {
    #[test]
    fn chat_message_round_trip_and_link_validation(
        text in printable_text(),
        kind in link_kind_strategy(),
        author_byte in any::<u8>(),
        payload in proptest::collection::vec(any::<u8>(), 1..=256),
        hint in prop::option::of("[a-z0-9:/._-]{1,48}"),
        flip_idx in any::<usize>(),
    ) {
        let link = ChatLink {
            kind,
            hash: Hash::digest(&payload),
            author: [author_byte; 32],
            hint,
        };
        prop_assert_eq!(link.holders(), vec![[author_byte; 32]]);
        prop_assert!(link.check().is_ok());

        if kind == ChatLinkKind::Blob {
            prop_assert!(link.verify_blob(&payload).is_ok());
            let mut tampered = payload.clone();
            let idx = flip_idx % tampered.len();
            tampered[idx] ^= 0x01;
            prop_assert_eq!(link.verify_blob(&tampered), Err(ChatError::Hash));
        } else {
            prop_assert_eq!(link.verify_blob(&payload), Err(ChatError::NotBlob));
        }

        // This ASCII strategy includes space-only input. The production
        // sanitizer trims it to empty, so it must be refused even with a
        // valid link. Exercise the rejected branch rather than filtering it.
        if text.trim().is_empty() {
            prop_assert!(matches!(
                ChatMessage::new(&text, vec![link.clone()]),
                Err(ChatError::Text(_))
            ));
        } else {
            let msg = ChatMessage::new(&text, vec![link.clone()]).unwrap();
            prop_assert!(msg.check().is_ok());

            let encoded = serde_json::to_string(&msg).unwrap();
            let decoded: ChatMessage = serde_json::from_str(&encoded).unwrap();
            prop_assert_eq!(decoded, msg);

            // Duplicate identical link is rejected.
            let dup = ChatMessage::new(&text, vec![link.clone(), link]);
            prop_assert!(matches!(dup, Err(ChatError::Links(_))));
        }

        // Oversize hint is rejected.
        let big_hint = ChatLink {
            kind,
            hash: Hash::digest(&payload),
            author: [author_byte; 32],
            hint: Some("x".repeat(MAX_HINT_BYTES + 1)),
        };
        prop_assert!(matches!(big_hint.check(), Err(ChatError::Hint(_))));
    }

    #[test]
    fn project_is_permutation_invariant_and_idempotent_under_duplicates(
        order in proptest::collection::vec(0usize..6usize, 6..=18),
        author_byte in any::<u8>(),
    ) {
        let ids: Vec<Hash> = (0u8..6u8).map(|i| Hash::digest(&[i, author_byte])).collect();
        let mk = |idx: usize, after: Vec<Hash>, backlink: Option<Hash>| ChatRecord {
            id: ids[idx],
            author: [author_byte; 32],
            after,
            backlink,
            message: ChatMessage::new(&format!("msg-{idx}"), Vec::new()).unwrap(),
        };

        // Causal DAG: 0 -> 1 -> 3, 0 -> 2 -> 3, 3 -> 4, 3 -> 5 (concurrent 1/2 and 4/5).
        let canonical_records = vec![
            mk(0, vec![], None),
            mk(1, vec![ids[0]], None),
            mk(2, vec![], Some(ids[0])),
            mk(3, vec![ids[1], ids[2]], None),
            mk(4, vec![ids[3]], None),
            mk(5, vec![], Some(ids[3])),
        ];

        let baseline = project(canonical_records.clone());
        prop_assert_eq!(baseline.len(), 6);

        // Permuted + duplicated delivery must produce the exact same timeline.
        let mut delivered: Vec<ChatRecord> = order.iter().map(|&i| canonical_records[i].clone()).collect();
        for rec in &canonical_records {
            delivered.push(rec.clone());
        }
        let projected = project(delivered);
        prop_assert_eq!(&projected, &baseline);

        // Causal parent precedes child in projected timeline.
        let pos: HashMap<Hash, usize> = projected
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id, i))
            .collect();
        prop_assert!(pos[&ids[0]] < pos[&ids[1]]);
        prop_assert!(pos[&ids[0]] < pos[&ids[2]]);
        prop_assert!(pos[&ids[1]] < pos[&ids[3]]);
        prop_assert!(pos[&ids[2]] < pos[&ids[3]]);
        prop_assert!(pos[&ids[3]] < pos[&ids[4]]);
        prop_assert!(pos[&ids[3]] < pos[&ids[5]]);

        // Verify causally_follows and visible_history.
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        for rec in &canonical_records {
            let mut p = rec.after.clone();
            if let Some(b) = rec.backlink {
                p.push(b);
            }
            parents.insert(rec.id, p);
        }
        prop_assert!(!causally_follows(&canonical_records[0], &ids[0], &parents));
        prop_assert!(causally_follows(&canonical_records[4], &ids[0], &parents));

        let full = visible_history(projected.clone(), &History::Full, None, &parents);
        prop_assert_eq!(full.len(), 6);
        let no_join = visible_history(projected.clone(), &History::FromJoin, None, &parents);
        prop_assert!(no_join.is_empty());
        let from_3 = visible_history(projected, &History::FromJoin, Some(&ids[3]), &parents);
        prop_assert_eq!(from_3.len(), 2);
    }

    #[test]
    fn send_rate_enforces_burst_cap_and_window_expiry(
        max in 1usize..=8usize,
        window_ms in 1u64..=10_000u64,
        base_ms in 0u64..=(u64::MAX - 50_000u64),
    ) {
        let mut rate = SendRate::new(ChatRateConfig { max, window_ms });
        for _ in 0..max {
            prop_assert!(rate.admit(base_ms));
        }
        // Burst saturated within window.
        prop_assert!(!rate.admit(base_ms));
        prop_assert!(!rate.admit(base_ms.saturating_add(window_ms - 1)));
        // Once full window elapses, admission reopens.
        prop_assert!(rate.admit(base_ms.saturating_add(window_ms)));
    }
}
