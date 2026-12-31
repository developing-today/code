//! Pass-5 property-based audit suite for `id_store::chat` (run `064656`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-31T06:46:56Z
//! - Local timestamp: 2026-12-31T00:46:56-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-31T06:46:56Z|2026-12-31T00:46:56-06:00`
//! - Refs: #2260, #2261, #3799, #3950, #5872, #6222
//!
//! Invariants covered:
//! 1. `project` is strictly permutation- and duplicate-delivery-invariant and respects
//!    every in-set `after` and `backlink` causal edge.
//! 2. `SendRate` sliding window admits up to `max` sends within `window_ms`, refuses
//!    excess without mutating the window, and recovers once a full `window_ms` elapses.
//! 3. `visible_history` enforces join causality across `History::Full`, `FromJoin`,
//!    `Recent`, and `Causal`, returning empty when `join` is absent on non-Full policies.
//! 4. `ChatMessage::new` enforces `MAX_LINKS` and exact-duplicate rejection (while
//!    allowing distinct hints), and `ChatLink::verify_blob` checks kind and digest.

use std::collections::HashMap;

use id_store::chat::{
    ChatError, ChatLink, ChatLinkKind, ChatMessage, ChatRateConfig, ChatRecord, MAX_LINKS,
    SendRate, causally_follows, project, visible_history,
};
use id_store::policy::History;
use p2panda_core::Hash;
use proptest::prelude::*;

fn err_case(err: impl std::fmt::Debug) -> TestCaseError {
    TestCaseError::fail(format!("unexpected error: {err:?}"))
}

fn h(seed: u8) -> Hash {
    Hash::digest([seed])
}

fn make_record(
    id: u8,
    author_seed: u8,
    after: Vec<Hash>,
    backlink: Option<Hash>,
) -> Result<ChatRecord, TestCaseError> {
    let message = ChatMessage::new(&format!("msg-{id}"), Vec::new()).map_err(err_case)?;
    Ok(ChatRecord {
        id: h(id),
        author: [author_seed; 32],
        after,
        backlink,
        message,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `project` must produce an identical timeline regardless of delivery
    /// permutation or duplicate records, and every in-set parent must precede
    /// its child.
    #[test]
    fn prop_project_is_permutation_and_duplicate_invariant_and_respects_causal_order(
        node_count in 2usize..=10usize,
        edge_mask in any::<u64>(),
        rotate_by in 0usize..16usize,
        dup_idx in 0usize..10usize,
    ) {
        let mut records = Vec::with_capacity(node_count);
        for i in 0..node_count {
            let mut after = Vec::new();
            let mut backlink = None;
            for j in 0..i {
                let bit = (i * 7 + j) % 64;
                if (edge_mask >> bit) & 1 == 1 {
                    if backlink.is_none() && (j % 2 == 0) {
                        backlink = Some(h(u8::try_from(j + 1).unwrap_or(1)));
                    } else {
                        after.push(h(u8::try_from(j + 1).unwrap_or(1)));
                    }
                }
            }
            let id_byte = u8::try_from(i + 1).unwrap_or(1);
            records.push(make_record(id_byte, id_byte, after, backlink)?);
        }

        let canonical = project(records.clone());
        prop_assert_eq!(canonical.len(), node_count);

        // Permute and inject a duplicate record.
        let mut permuted = records.clone();
        let rot = rotate_by % node_count;
        permuted.rotate_left(rot);
        let dup_target = records[dup_idx % node_count].clone();
        permuted.push(dup_target);

        let from_permuted = project(permuted);
        prop_assert_eq!(&from_permuted, &canonical);

        // Verify every in-set causal parent appears strictly before its child.
        let pos: HashMap<Hash, usize> = canonical
            .iter()
            .enumerate()
            .map(|(idx, rec)| (rec.id, idx))
            .collect();
        for (child_pos, rec) in canonical.iter().enumerate() {
            for parent in &rec.after {
                if let Some(&parent_pos) = pos.get(parent) {
                    prop_assert!(parent_pos < child_pos);
                }
            }
            if let Some(backlink) = &rec.backlink
                && let Some(&parent_pos) = pos.get(backlink)
            {
                prop_assert!(parent_pos < child_pos);
            }
        }
    }

    /// `SendRate` admits `max` sends in a window, rejects additional sends
    /// before `window_ms` elapses, and admits a fresh burst once expired.
    #[test]
    fn prop_send_rate_sliding_window_enforces_cap_and_recovers_after_window(
        max in 1usize..=10usize,
        window_ms in 10u64..=5_000u64,
        t0 in 1_000u64..100_000u64,
        mid_offset in 0u64..9u64,
    ) {
        let mut limiter = SendRate::new(ChatRateConfig { max, window_ms });
        for _ in 0..max {
            prop_assert!(limiter.admit(t0));
        }

        // Still inside the window: must refuse and not record refused attempts.
        let t_mid = t0.saturating_add(mid_offset % window_ms);
        prop_assert!(!limiter.admit(t_mid));
        prop_assert!(!limiter.admit(t_mid));

        // Exactly one full window later: previous sends have expired.
        let t_recovered = t0.saturating_add(window_ms);
        for _ in 0..max {
            prop_assert!(limiter.admit(t_recovered));
        }
        prop_assert!(!limiter.admit(t_recovered));
    }

    /// `visible_history` returns the full timeline for `History::Full`,
    /// filters strictly to records causally following `join` for `FromJoin`,
    /// `Recent`, and `Causal`, and returns empty when `join` is `None`.
    #[test]
    fn prop_visible_history_enforces_join_causality_across_policies(
        pre_count in 1usize..=3usize,
        post_count in 1usize..=3usize,
        recent_epochs in 1u32..=10u32,
    ) {
        let join_id = h(50);
        let mut records = Vec::new();
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();

        for i in 0..pre_count {
            let id_byte = u8::try_from(i + 1).unwrap_or(1);
            let rec = make_record(id_byte, 1, Vec::new(), None)?;
            parents.insert(rec.id, Vec::new());
            records.push(rec);
        }

        let mut prev = join_id;
        for i in 0..post_count {
            let id_byte = u8::try_from(60 + i).unwrap_or(60);
            let rec = make_record(id_byte, 2, vec![prev], None)?;
            parents.insert(rec.id, vec![prev]);
            prev = rec.id;
            records.push(rec);
        }

        let timeline = project(records);
        let full = visible_history(timeline.clone(), &History::Full, None, &parents);
        prop_assert_eq!(full.len(), pre_count + post_count);

        for policy in [
            History::FromJoin,
            History::Recent(recent_epochs),
            History::Causal,
        ] {
            let no_join = visible_history(timeline.clone(), &policy, None, &parents);
            prop_assert!(no_join.is_empty());

            let with_join = visible_history(timeline.clone(), &policy, Some(&join_id), &parents);
            prop_assert_eq!(with_join.len(), post_count);
            for rec in &with_join {
                prop_assert!(causally_follows(rec, &join_id, &parents));
            }
        }
    }

    /// `ChatMessage::new` enforces `MAX_LINKS` and exact-duplicate link
    /// rejection while allowing distinct hints; `ChatLink::verify_blob`
    /// validates kind and BLAKE3 digest.
    #[test]
    fn prop_chat_message_and_link_bounds_and_blob_verification(
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        flip_byte in 1u8..=255u8,
    ) {
        let digest = Hash::digest(&payload);
        let blob = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: digest,
            author: [7u8; 32],
            hint: Some("node-a".to_owned()),
        };
        prop_assert_eq!(blob.verify_blob(&payload), Ok(()));

        let mut corrupted = payload.clone();
        corrupted[0] ^= flip_byte;
        prop_assert_eq!(blob.verify_blob(&corrupted), Err(ChatError::Hash));

        let event_link = ChatLink {
            kind: ChatLinkKind::Event,
            hash: digest,
            author: [7u8; 32],
            hint: None,
        };
        prop_assert_eq!(event_link.verify_blob(&payload), Err(ChatError::NotBlob));

        // Exact duplicate link is rejected, but differing hint is allowed.
        prop_assert!(matches!(
            ChatMessage::new("hello", vec![blob.clone(), blob.clone()]),
            Err(ChatError::Links(_))
        ));
        let mut alt_hint = blob.clone();
        alt_hint.hint = Some("node-b".to_owned());
        prop_assert!(ChatMessage::new("hello", vec![blob, alt_hint]).is_ok());

        // Exceeding MAX_LINKS fails with ChatError::Links.
        let too_many: Vec<ChatLink> = (0..=MAX_LINKS)
            .map(|i| ChatLink {
                kind: ChatLinkKind::Object,
                hash: h(u8::try_from(i + 1).unwrap_or(1)),
                author: [3u8; 32],
                hint: None,
            })
            .collect();
        prop_assert!(matches!(
            ChatMessage::new("too many links", too_many),
            Err(ChatError::Links(_))
        ));
    }
}
