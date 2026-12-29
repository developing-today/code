//! Property-based invariants for `id_worlds::world::WorldHandle`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/world/handle.rs`.
//! Refs #20785.

#![allow(missing_docs)]

use id_worlds::world::{CapabilityBounds, WorldCore, WorldHandle, WorldLimits, WorldScopes};
use proptest::prelude::*;

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}"
}

fn participant_name_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z][a-zA-Z0-9_-]{1,18}"
}

fn chat_line_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 _.,!?-]{1,48}".prop_filter("non-blank chat", |s| !s.trim().is_empty())
}

#[test]
fn host_device_manifest_is_deterministic_and_headless() {
    let first = WorldHandle::host_device_manifest();
    let second = WorldHandle::host_device_manifest();
    assert_eq!(first, second);
    assert_eq!(first.display["kind"].as_str(), Some("headless"));
    assert_eq!(first.input["keys"].as_u64(), Some(0));
    assert_eq!(first.input["text_entry"].as_str(), Some("none"));
    assert_eq!(first.network["transport"].as_str(), Some("https"));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn writer_handle_initial_posture_and_monotonic_events(
        world_id in world_id_strategy(),
        name in participant_name_strategy(),
        messages in proptest::collection::vec(chat_line_strategy(), 1..=4),
        input_payload in proptest::collection::vec(any::<u8>(), 1..=32),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        if let Ok(rt) = rt {
            rt.block_on(async move {
                let core = WorldCore::new(world_id, WorldLimits::default());
                assert!(core.is_ok());
                let Ok(core) = core else { return };
                let handle = WorldHandle::spawn(core);

                assert!(!handle.is_read_only());
                assert!(handle.replica_cursor().is_none());
                assert!(handle.replica_status().is_none());
                assert_eq!(handle.records().0, 0);
                assert!(matches!(handle.program_healthy().await, Ok(true)));

                let issued = handle
                    .issue(
                        name,
                        WorldScopes::JOIN.union(WorldScopes::CHAT).union(WorldScopes::INPUT).union(WorldScopes::HISTORY),
                    )
                    .await;
                assert!(issued.is_ok());
                let Ok((_participant, token)) = issued else { return };

                let mut prev_seq = 0_u64;
                for msg in &messages {
                    let ev = handle.chat(token.clone(), msg.clone()).await;
                    assert!(ev.is_ok());
                    if let Ok(ev) = ev {
                        assert_eq!(ev.sequence, prev_seq + 1);
                        prev_seq = ev.sequence;
                    }
                }

                let inp = handle.input(token.clone(), input_payload).await;
                assert!(inp.is_ok());
                if let Ok(ev) = inp {
                    assert_eq!(ev.sequence, prev_seq + 1);
                    prev_seq = ev.sequence;
                }

                let page = handle.events_after(token.clone(), 0).await;
                assert!(page.is_ok());
                if let Ok(page) = page {
                    assert_eq!(page.current_sequence, prev_seq);
                    assert!(!page.needs_snapshot);
                    assert_eq!(page.events.len(), messages.len() + 1);
                }

                let ahead = handle.events_after(token, prev_seq.saturating_add(1)).await;
                assert!(ahead.is_ok());
                if let Ok(ahead) = ahead {
                    assert!(ahead.needs_snapshot);
                    assert!(ahead.events.is_empty());
                }
            });
        }
    }

    #[test]
    fn handle_attenuate_and_revoke_cascades_to_delegate(
        world_id in world_id_strategy(),
        parent_name in participant_name_strategy(),
        child_name in participant_name_strategy(),
        msg in chat_line_strategy(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        if let Ok(rt) = rt {
            rt.block_on(async move {
                let core = WorldCore::new(world_id, WorldLimits::default());
                assert!(core.is_ok());
                let Ok(core) = core else { return };
                let handle = WorldHandle::spawn(core);

                // DELEGATE is required for the attenuate below under the
                // current WorldScopes::attenuate contract.
                let parent = handle
                    .issue(parent_name, WorldScopes::JOIN.union(WorldScopes::CHAT).union(WorldScopes::DELEGATE))
                    .await;
                assert!(parent.is_ok());
                let Ok((parent_p, parent_tok)) = parent else { return };

                let child = handle
                    .attenuate(
                        parent_tok.clone(),
                        WorldScopes::JOIN.union(WorldScopes::CHAT),
                        CapabilityBounds::default(),
                        child_name,
                    )
                    .await;
                assert!(child.is_ok());
                let Ok((_child_p, child_tok)) = child else { return };

                assert!(handle.chat(child_tok.clone(), msg.clone()).await.is_ok());

                let revoked = handle.revoke(parent_p.id).await;
                assert!(matches!(revoked, Ok(true)));
                let revoked_again = handle.revoke(parent_p.id).await;
                assert!(matches!(revoked_again, Ok(false)));

                assert!(handle.chat(parent_tok, msg.clone()).await.is_err());
                assert!(handle.chat(child_tok, msg).await.is_err());
            });
        }
    }
}
