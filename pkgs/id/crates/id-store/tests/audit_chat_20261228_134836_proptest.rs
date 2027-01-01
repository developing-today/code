//! Additive property-based tests for `id_store::chat`
//! (audit batch `id-store-audit-chat-20261228-134836-v1`, Refs #3799, #3950, #4405, #5872).

use std::collections::{HashMap, HashSet};

use id_store::chat::{
    CHAT_MESSAGE_KIND, ChatError, ChatLink, ChatLinkKind, ChatMessage, ChatRateConfig, ChatRecord,
    MAX_HINT_BYTES, MAX_LINKS, SendRate, causally_follows, is_chat_message_kind, project,
    visible_history,
};
use id_store::policy::History;
use p2panda_core::Hash;
use proptest::prelude::*;

fn tagged_hash(tag: u8, n: u16) -> Hash {
    let mut bytes = [0u8; 32];
    bytes[0] = tag;
    bytes[1..3].copy_from_slice(&n.to_be_bytes());
    Hash::from_bytes(bytes)
}

fn arb_clean_text() -> impl Strategy<Value = String> {
    "[A-Za-z0-9 .,!?_-]{1,64}"
}

// The projection property requires two admitted messages. Keep whitespace
// on both sides while generating at least one non-whitespace character.
fn arb_admitted_text() -> impl Strategy<Value = String> {
    "[A-Za-z0-9 .,!?_-]{0,31}[A-Za-z0-9.,!?_-][A-Za-z0-9 .,!?_-]{0,32}"
}

fn arb_unknown_kind() -> impl Strategy<Value = String> {
    "[a-z]{4,14}".prop_filter("must not match known kinds", |s| {
        s != "blob" && s != "event" && s != "object"
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_chat_link_unknown_kind_tolerant_decode_and_deny_unknown_fields(
        unknown_kind in arb_unknown_kind(),
        author_byte in any::<u8>(),
        hash_idx in any::<u16>(),
        hint_text in "[A-Za-z0-9._:/-]{1,32}",
    ) {
        prop_assert!(is_chat_message_kind(CHAT_MESSAGE_KIND));
        prop_assert!(!is_chat_message_kind(&unknown_kind));

        let author = [author_byte; 32];
        let hash = tagged_hash(1, hash_idx);
        let original = ChatLink {
            kind: ChatLinkKind::Blob,
            hash,
            author,
            hint: Some(hint_text.clone()),
        };

        let mut value = serde_json::to_value(&original)
            .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert("kind".to_owned(), serde_json::Value::String(unknown_kind));
        }
        let decoded: ChatLink = serde_json::from_value(value.clone())
            .map_err(|err| TestCaseError::fail(format!("tolerant decode failed: {err}")))?;

        prop_assert_eq!(decoded.kind, ChatLinkKind::Unknown);
        prop_assert_eq!(decoded.hash, hash);
        prop_assert_eq!(decoded.author, author);
        prop_assert_eq!(decoded.hint.as_deref(), Some(hint_text.as_str()));
        prop_assert!(decoded.check().is_ok());
        prop_assert_eq!(decoded.holders(), vec![author]);
        prop_assert_eq!(decoded.verify_blob(b"payload"), Err(ChatError::NotBlob));

        if let Some(obj) = value.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
        }
        let extra_link_res = serde_json::from_value::<ChatLink>(value);
        prop_assert!(extra_link_res.is_err());

        let msg = ChatMessage::new("hello", Vec::new())
            .map_err(|err| TestCaseError::fail(format!("ChatMessage::new failed: {err}")))?;
        let mut msg_val = serde_json::to_value(&msg)
            .map_err(|err| TestCaseError::fail(format!("msg to_value failed: {err}")))?;
        if let Some(obj) = msg_val.as_object_mut() {
            obj.insert("extra_field".to_owned(), serde_json::Value::from(1u8));
        }
        let extra_msg_res = serde_json::from_value::<ChatMessage>(msg_val);
        prop_assert!(extra_msg_res.is_err());
    }

    #[test]
    fn prop_distinct_hints_allowed_and_exact_duplicate_or_nfd_links_handled(
        text in arb_clean_text(),
        hash_idx in any::<u16>(),
        author_byte in any::<u8>(),
    ) {
        let hash = tagged_hash(2, hash_idx);
        let author = [author_byte; 32];

        let link_none = ChatLink {
            kind: ChatLinkKind::Object,
            hash,
            author,
            hint: None,
        };
        let link_hint_a = ChatLink {
            kind: ChatLinkKind::Object,
            hash,
            author,
            hint: Some("relay-a".to_owned()),
        };
        let link_hint_b = ChatLink {
            kind: ChatLinkKind::Object,
            hash,
            author,
            hint: Some("relay-b".to_owned()),
        };

        // Keep the rejection case, then independently exercise the link
        // invariants over admitted text for every generated link set.
        let text = if text.trim().is_empty() {
            prop_assert!(matches!(
                ChatMessage::new(&text, vec![link_none.clone()]),
                Err(ChatError::Text(_))
            ));
            "fixture".to_owned()
        } else {
            text
        };
        let ok_msg = ChatMessage::new(
            &text,
            vec![link_none.clone(), link_hint_a, link_hint_b],
        );
        prop_assert!(ok_msg.is_ok());

        // NFC and NFD forms of the same hint collide after ChatMessage::new normalizes to NFC.
        let link_nfc = ChatLink {
            kind: ChatLinkKind::Event,
            hash,
            author,
            hint: Some("caf\u{00E9}".to_owned()),
        };
        let link_nfd = ChatLink {
            kind: ChatLinkKind::Event,
            hash,
            author,
            hint: Some("cafe\u{0301}".to_owned()),
        };
        let dup_res = ChatMessage::new(&text, vec![link_nfc, link_nfd]);
        prop_assert!(matches!(dup_res, Err(ChatError::Links(_))));

        // Exact UTF-8 multibyte MAX_HINT_BYTES boundary (64 * 2-byte NFC 'é' = 128 bytes).
        let exact_hint = "\u{00E9}".repeat(MAX_HINT_BYTES / 2);
        prop_assert_eq!(exact_hint.len(), MAX_HINT_BYTES);
        let boundary_ok = ChatLink {
            kind: ChatLinkKind::Blob,
            hash,
            author,
            hint: Some(exact_hint.clone()),
        };
        prop_assert!(boundary_ok.check().is_ok());

        let mut over_hint = exact_hint;
        over_hint.push('z');
        prop_assert_eq!(over_hint.len(), MAX_HINT_BYTES + 1);
        let boundary_err = ChatLink {
            kind: ChatLinkKind::Blob,
            hash,
            author,
            hint: Some(over_hint),
        };
        prop_assert!(matches!(boundary_err.check(), Err(ChatError::Hint(_))));

        // Exact MAX_LINKS passes; MAX_LINKS + 1 is rejected.
        let mut max_links = Vec::with_capacity(MAX_LINKS + 1);
        for i in 0..MAX_LINKS {
            let idx = u16::try_from(i)
                .map_err(|err| TestCaseError::fail(format!("u16 conversion failed: {err}")))?;
            max_links.push(ChatLink {
                kind: ChatLinkKind::Event,
                hash: tagged_hash(3, idx),
                author,
                hint: None,
            });
        }
        prop_assert!(ChatMessage::new(&text, max_links.clone()).is_ok());
        max_links.push(ChatLink {
            kind: ChatLinkKind::Event,
            hash: tagged_hash(3, 999),
            author,
            hint: None,
        });
        prop_assert!(matches!(
            ChatMessage::new(&text, max_links),
            Err(ChatError::Links(_))
        ));
    }

    #[test]
    fn prop_project_handles_backlink_chains_cycles_and_duplicate_first_delivery_wins(
        first_text in arb_admitted_text(),
        second_text in arb_admitted_text(),
        chain_len in 2usize..=6,
    ) {
        // 1. Duplicate ID: first delivery wins.
        let dup_id = tagged_hash(10, 1);
        let msg_first = ChatMessage::new(&first_text, Vec::new())
            .map_err(|err| TestCaseError::fail(format!("msg_first failed: {err}")))?;
        let msg_second = ChatMessage::new(&second_text, Vec::new())
            .map_err(|err| TestCaseError::fail(format!("msg_second failed: {err}")))?;
        let rec_first = ChatRecord {
            id: dup_id,
            author: [1u8; 32],
            after: Vec::new(),
            backlink: None,
            message: msg_first.clone(),
        };
        let rec_second = ChatRecord {
            id: dup_id,
            author: [2u8; 32],
            after: Vec::new(),
            backlink: None,
            message: msg_second,
        };
        let deduped = project(vec![rec_first, rec_second]);
        prop_assert_eq!(deduped.len(), 1);
        prop_assert_eq!(deduped.first().map(|r| &r.message), Some(&msg_first));
        prop_assert_eq!(deduped.first().map(|r| r.author), Some([1u8; 32]));

        // 2. Backlink chain respects causal order regardless of delivery reversal.
        let mut chain = Vec::with_capacity(chain_len);
        for i in 0..chain_len {
            let idx = u16::try_from(i)
                .map_err(|err| TestCaseError::fail(format!("u16 conversion failed: {err}")))?;
            let id = tagged_hash(11, u16::MAX - idx);
            let backlink = if i == 0 {
                None
            } else {
                let prev = u16::try_from(i - 1)
                    .map_err(|err| TestCaseError::fail(format!("u16 conversion failed: {err}")))?;
                Some(tagged_hash(11, u16::MAX - prev))
            };
            chain.push(ChatRecord {
                id,
                author: [1u8; 32],
                after: Vec::new(),
                backlink,
                message: ChatMessage::new(&format!("step-{i}"), Vec::new())
                    .map_err(|err| TestCaseError::fail(format!("chain msg failed: {err}")))?,
            });
        }
        let mut reversed = chain.clone();
        reversed.reverse();
        let proj_fwd = project(chain.clone());
        let proj_rev = project(reversed);
        prop_assert_eq!(&proj_fwd, &proj_rev);
        let expected_ids: Vec<Hash> = chain.iter().map(|r| r.id).collect();
        let actual_ids: Vec<Hash> = proj_fwd.iter().map(|r| r.id).collect();
        prop_assert_eq!(actual_ids, expected_ids);

        // 3. Cycle fallback preserves all messages and appends cycle in ascending ID order.
        let root_id = tagged_hash(12, 1);
        let cyc_a = tagged_hash(12, 2);
        let cyc_b = tagged_hash(12, 3);
        let root_rec = ChatRecord {
            id: root_id,
            author: [1u8; 32],
            after: Vec::new(),
            backlink: None,
            message: ChatMessage::new("root", Vec::new())
                .map_err(|err| TestCaseError::fail(format!("root msg failed: {err}")))?,
        };
        let cyc_a_rec = ChatRecord {
            id: cyc_a,
            author: [2u8; 32],
            after: vec![cyc_b],
            backlink: None,
            message: ChatMessage::new("cyc-a", Vec::new())
                .map_err(|err| TestCaseError::fail(format!("cyc-a msg failed: {err}")))?,
        };
        let cyc_b_rec = ChatRecord {
            id: cyc_b,
            author: [3u8; 32],
            after: vec![cyc_a],
            backlink: None,
            message: ChatMessage::new("cyc-b", Vec::new())
                .map_err(|err| TestCaseError::fail(format!("cyc-b msg failed: {err}")))?,
        };
        let proj_cyc = project(vec![cyc_b_rec, cyc_a_rec, root_rec]);
        let cyc_ids: Vec<Hash> = proj_cyc.iter().map(|r| r.id).collect();
        prop_assert_eq!(cyc_ids, vec![root_id, cyc_a, cyc_b]);
    }

    #[test]
    fn prop_send_rate_backward_clock_zero_max_and_exact_window_expiry(
        max in 1usize..=8,
        window_ms in 10u64..=5_000u64,
        base_t in 10_000u64..=100_000u64,
        rewind_ms in 1u64..=5_000u64,
    ) {
        // Zero max never admits.
        let mut zero_rate = SendRate::new(ChatRateConfig { max: 0, window_ms });
        prop_assert!(!zero_rate.admit(base_t));
        prop_assert!(!zero_rate.admit(base_t.saturating_add(window_ms)));

        let mut rate = SendRate::new(ChatRateConfig { max, window_ms });
        for _ in 0..max {
            prop_assert!(rate.admit(base_t));
        }
        // Saturated at base_t.
        prop_assert!(!rate.admit(base_t));

        // Backward clock step must fail closed (never evict newer sends).
        prop_assert!(!rate.admit(base_t.saturating_sub(rewind_ms)));

        // Still saturated 1ms before full window expiry.
        prop_assert!(!rate.admit(base_t.saturating_add(window_ms - 1)));

        // Exactly at base_t + window_ms, all sends at base_t expire and a new send is admitted.
        prop_assert!(rate.admit(base_t.saturating_add(window_ms)));
    }

    #[test]
    fn prop_visible_history_and_causally_follows_across_all_policies(
        recent_epochs in 1u32..=16u32,
    ) {
        let pre_id = tagged_hash(20, 1);
        let join_id = tagged_hash(20, 2);
        let conc_id = tagged_hash(20, 3);
        let post_after_id = tagged_hash(20, 4);
        let post_backlink_id = tagged_hash(20, 5);

        let mk = |id: Hash, after: Vec<Hash>, backlink: Option<Hash>, label: &str| -> Result<ChatRecord, TestCaseError> {
            Ok(ChatRecord {
                id,
                author: [1u8; 32],
                after,
                backlink,
                message: ChatMessage::new(label, Vec::new())
                    .map_err(|err| TestCaseError::fail(format!("mk msg failed: {err}")))?,
            })
        };

        let pre_rec = mk(pre_id, Vec::new(), None, "pre")?;
        let conc_rec = mk(conc_id, vec![pre_id], None, "concurrent")?;
        let post_after = mk(post_after_id, vec![join_id], None, "post-after")?;
        let post_backlink = mk(post_backlink_id, Vec::new(), Some(post_after_id), "post-backlink")?;

        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        parents.insert(pre_id, Vec::new());
        parents.insert(join_id, vec![pre_id]);
        parents.insert(conc_id, vec![pre_id]);
        parents.insert(post_after_id, vec![join_id]);
        parents.insert(post_backlink_id, vec![post_after_id]);

        // Acyclic self-check: a record does not follow itself.
        prop_assert!(!causally_follows(&post_after, &post_after_id, &parents));
        prop_assert!(causally_follows(&post_after, &join_id, &parents));
        prop_assert!(causally_follows(&post_backlink, &join_id, &parents));
        prop_assert!(!causally_follows(&pre_rec, &join_id, &parents));
        prop_assert!(!causally_follows(&conc_rec, &join_id, &parents));

        let timeline = project(vec![pre_rec, conc_rec, post_after, post_backlink]);

        // History::Full returns whole timeline even with join == None.
        let full_none = visible_history(timeline.clone(), &History::Full, None, &parents);
        prop_assert_eq!(full_none.len(), timeline.len());

        // FromJoin, Recent(n), Causal all return empty when join == None.
        for policy in [History::FromJoin, History::Recent(recent_epochs), History::Causal] {
            let hidden = visible_history(timeline.clone(), &policy, None, &parents);
            prop_assert!(hidden.is_empty());

            let vis = visible_history(timeline.clone(), &policy, Some(&join_id), &parents);
            let vis_ids: HashSet<Hash> = vis.iter().map(|r| r.id).collect();
            prop_assert_eq!(vis_ids.len(), 2);
            prop_assert!(vis_ids.contains(&post_after_id));
            prop_assert!(vis_ids.contains(&post_backlink_id));
            prop_assert!(!vis_ids.contains(&pre_id));
            prop_assert!(!vis_ids.contains(&conc_id));
        }

        // Cyclic parent map terminates cleanly when searching for an absent ancestor.
        let cyc_x = tagged_hash(21, 1);
        let cyc_y = tagged_hash(21, 2);
        let absent = tagged_hash(21, 9);
        let mut cyclic_parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        cyclic_parents.insert(cyc_x, vec![cyc_y]);
        cyclic_parents.insert(cyc_y, vec![cyc_x]);
        let cyc_rec = mk(cyc_x, vec![cyc_y], None, "cyclic")?;
        prop_assert!(!causally_follows(&cyc_rec, &absent, &cyclic_parents));
    }
}
