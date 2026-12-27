//! Property-based invariants for `id_worlds::world` event fanout and
//! admin-history retention / byte-accounting contracts (Wave 28, `20261225-030035`).
//!
//! Audited submodules:
//! - `pkgs/id/crates/id-worlds/src/world/fanout.rs`
//! - `pkgs/id/crates/id-worlds/src/world/core/admin_history.rs`
//!
//! Refs #20785.

#![allow(missing_docs)]

use id_worlds::world::{
    CapabilityBounds, WorldCore, WorldEvent, WorldEventKind, WorldHandle, WorldLimits, WorldScopes,
};
use proptest::prelude::*;

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}"
}

fn chat_msg_strategy() -> impl Strategy<Value = String> {
    // Production sanitizes chat text and refuses whatever sanitizes to
    // empty ("chat message must not be empty"), so generated messages
    // always carry a leading alphanumeric character.
    "[a-zA-Z0-9][a-zA-Z0-9 _.-]{0,31}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn world_handle_fanout_delivers_identical_ordered_events_to_all_subscribers(
        world_id in world_id_strategy(),
        subscriber_count in 1_usize..=4,
        messages in prop::collection::vec(chat_msg_strategy(), 1..=10),
    ) {
        let rt_res = tokio::runtime::Builder::new_current_thread().enable_all().build();
        prop_assert!(rt_res.is_ok());
        if let Ok(rt) = rt_res {
            let outcome: Result<(), String> = rt.block_on(async move {
                let core = WorldCore::new(&world_id, WorldLimits::default())
                    .map_err(|e| format!("WorldCore::new failed: {e}"))?;
                let handle = WorldHandle::spawn(core);
                let (_participant, tok) = handle
                    .issue("speaker", WorldScopes::JOIN.union(WorldScopes::CHAT))
                    .await
                    .map_err(|e| format!("issue failed: {e}"))?;

                let mut receivers: Vec<_> = (0..subscriber_count).map(|_| handle.subscribe()).collect();
                let mut emitted = Vec::with_capacity(messages.len());
                for msg in &messages {
                    let ev = handle
                        .chat(tok.clone(), msg.clone())
                        .await
                        .map_err(|e| format!("chat failed: {e}"))?;
                    emitted.push(ev);
                }

                for (rx_idx, rx) in receivers.iter_mut().enumerate() {
                    for (ev_idx, expected) in emitted.iter().enumerate() {
                        let got = rx
                            .try_recv()
                            .map_err(|e| format!("rx {rx_idx} missing event {ev_idx}: {e}"))?;
                        if &got != expected {
                            return Err(format!("rx {rx_idx} event {ev_idx} mismatch"));
                        }
                    }
                }
                let _ = handle.shutdown().await;
                Ok(())
            });
            prop_assert!(outcome.is_ok(), "fanout delivery invariant failed: {:?}", outcome.err());
        }
    }

    #[test]
    fn world_handle_fanout_dropping_subset_of_subscribers_preserves_remaining(
        world_id in world_id_strategy(),
        initial_subs in 2_usize..=5,
        drop_count in 1_usize..=4,
        first_msg in chat_msg_strategy(),
        second_msg in chat_msg_strategy(),
    ) {
        let rt_res = tokio::runtime::Builder::new_current_thread().enable_all().build();
        prop_assert!(rt_res.is_ok());
        if let Ok(rt) = rt_res {
            let outcome: Result<(), String> = rt.block_on(async move {
                let core = WorldCore::new(&world_id, WorldLimits::default())
                    .map_err(|e| format!("WorldCore::new failed: {e}"))?;
                let handle = WorldHandle::spawn(core);
                let (_participant, tok) = handle
                    .issue("speaker", WorldScopes::JOIN.union(WorldScopes::CHAT))
                    .await
                    .map_err(|e| format!("issue failed: {e}"))?;

                let mut receivers: Vec<_> = (0..initial_subs).map(|_| handle.subscribe()).collect();
                let ev1 = handle
                    .chat(tok.clone(), first_msg)
                    .await
                    .map_err(|e| format!("first chat failed: {e}"))?;
                for rx in &mut receivers {
                    let got = rx.try_recv().map_err(|e| format!("missing ev1: {e}"))?;
                    if got != ev1 {
                        return Err(String::from("ev1 mismatch"));
                    }
                }

                let keep = initial_subs.saturating_sub(drop_count.min(initial_subs - 1));
                receivers.truncate(keep);

                let ev2 = handle
                    .chat(tok, second_msg)
                    .await
                    .map_err(|e| format!("second chat failed: {e}"))?;
                if ev2.sequence != ev1.sequence.saturating_add(1) {
                    return Err(String::from("sequence did not increment by 1"));
                }
                for rx in &mut receivers {
                    let got = rx.try_recv().map_err(|e| format!("missing ev2: {e}"))?;
                    if got != ev2 {
                        return Err(String::from("ev2 mismatch"));
                    }
                }
                let _ = handle.shutdown().await;
                Ok(())
            });
            prop_assert!(outcome.is_ok(), "fanout partial-drop invariant failed: {:?}", outcome.err());
        }
    }

    #[test]
    fn world_core_retained_events_cap_bounds_snapshot_window_and_preserves_order(
        world_id in world_id_strategy(),
        retained_cap in 1_usize..=12,
        messages in prop::collection::vec(chat_msg_strategy(), 1..=24),
    ) {
        let limits = WorldLimits {
            retained_events: retained_cap,
            ..WorldLimits::default()
        };
        let core_res = WorldCore::new(&world_id, limits);
        prop_assert!(core_res.is_ok());
        if let Ok(mut core) = core_res {
            let cap_res = core.issue_capability("admin", WorldScopes::ALL, CapabilityBounds::default());
            prop_assert!(cap_res.is_ok());
            if let Ok((_participant, tok)) = cap_res {
                for msg in &messages {
                    let ev = core.chat(&tok, msg);
                    prop_assert!(ev.is_ok());
                }
                let total = messages.len() as u64;
                prop_assert_eq!(core.current_sequence(), total);

                let snap_res = core.snapshot(&tok);
                prop_assert!(snap_res.is_ok());
                if let Ok(snap) = snap_res {
                    prop_assert_eq!(snap.current_sequence, total);
                    prop_assert!(snap.events.len() <= retained_cap);
                    let expected_len = messages.len().min(retained_cap);
                    prop_assert_eq!(snap.events.len(), expected_len);
                    let expected_start = total.saturating_sub(expected_len as u64).saturating_add(1);
                    for (offset, ev) in snap.events.iter().enumerate() {
                        prop_assert_eq!(ev.sequence, expected_start.saturating_add(offset as u64));
                    }
                }
            }
        }
    }

    #[test]
    fn world_core_events_after_signals_needs_snapshot_only_when_behind_window(
        world_id in world_id_strategy(),
        retained_cap in 2_usize..=8,
        extra in 1_usize..=8,
    ) {
        let limits = WorldLimits {
            retained_events: retained_cap,
            ..WorldLimits::default()
        };
        let core_res = WorldCore::new(&world_id, limits);
        prop_assert!(core_res.is_ok());
        if let Ok(mut core) = core_res {
            let cap_res = core.issue_capability("admin", WorldScopes::ALL, CapabilityBounds::default());
            prop_assert!(cap_res.is_ok());
            if let Ok((_participant, tok)) = cap_res {
                let total = retained_cap.saturating_add(extra);
                for idx in 0..total {
                    let res = core.chat(&tok, &format!("msg-{idx}"));
                    prop_assert!(res.is_ok());
                }
                let total_u64 = total as u64;
                let oldest = total_u64.saturating_sub(retained_cap as u64).saturating_add(1);

                // Cursor 0 is strictly behind oldest_retained_sequence when extra >= 1.
                let stale_page = core.events_after(&tok, 0);
                prop_assert!(stale_page.is_ok());
                if let Ok(page) = stale_page {
                    prop_assert!(page.needs_snapshot);
                }

                // Cursor at oldest - 1 can catch up cleanly without a snapshot.
                let fresh_page = core.events_after(&tok, oldest.saturating_sub(1));
                prop_assert!(fresh_page.is_ok());
                if let Ok(page) = fresh_page {
                    prop_assert!(!page.needs_snapshot);
                    prop_assert_eq!(page.events.len(), retained_cap);
                }

                // Cursor at head yields empty tail without needing a snapshot.
                let head_page = core.events_after(&tok, total_u64);
                prop_assert!(head_page.is_ok());
                if let Ok(page) = head_page {
                    prop_assert!(!page.needs_snapshot);
                    prop_assert!(page.events.is_empty());
                }
            }
        }
    }

    #[test]
    fn world_event_json_roundtrip_and_byte_length_are_deterministic(
        sequence in 1_u64..100_000,
        participant_id in 0_u64..10_000,
        body in chat_msg_strategy(),
    ) {
        let ev = WorldEvent {
            sequence,
            participant_id,
            kind: WorldEventKind::Chat(body),
        };
        let encoded_vec = serde_json::to_vec(&ev);
        let encoded_str = serde_json::to_string(&ev);
        prop_assert!(encoded_vec.is_ok());
        prop_assert!(encoded_str.is_ok());
        if let (Ok(bytes), Ok(text)) = (encoded_vec, encoded_str) {
            prop_assert!(!bytes.is_empty());
            prop_assert_eq!(bytes.len(), text.len());
            let decoded: Result<WorldEvent, _> = serde_json::from_slice(&bytes);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtripped) = decoded {
                prop_assert_eq!(roundtripped, ev);
            }
        }
    }
}
