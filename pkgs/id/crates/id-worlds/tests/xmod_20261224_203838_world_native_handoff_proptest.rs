//! Additive property-based tests for `id_worlds::world::native_handoff` and
//! `id_worlds::world_native` (Run `20261224-203838`, Rank #4).

use id_worlds::world::native_handoff::{
    HandoffFrame, HandoffRefusal, MAX_HANDOFF_FRAME_BYTES, NativeHandoffPeer, native_socket_path,
};
use id_worlds::world_native::is_native_module;
use proptest::prelude::*;

fn arb_refusal() -> impl Strategy<Value = HandoffRefusal> {
    prop_oneof![
        any::<u64>().prop_map(|current_epoch| HandoffRefusal::StaleEpoch { current_epoch }),
        (any::<u64>(), any::<u64>(), any::<u64>()).prop_map(
            |(replayed_position, target_position, outgoing_epoch)| {
                HandoffRefusal::BarrierPending {
                    replayed_position,
                    target_position,
                    outgoing_epoch,
                }
            }
        ),
        "[a-zA-Z0-9 _:-]{0,48}".prop_map(|error| HandoffRefusal::BadPrefix { error }),
    ]
}

fn arb_frame() -> impl Strategy<Value = HandoffFrame> {
    prop_oneof![
        (
            "[a-z][a-z0-9_-]{0,24}",
            any::<u64>(),
            proptest::option::of(any::<u64>()),
            proptest::option::of(any::<u64>()),
        )
            .prop_map(
                |(to_holder, epoch, expires_at_ms, mirror_confirmed_position)| {
                    HandoffFrame::Initiate {
                        to_holder,
                        epoch,
                        expires_at_ms,
                        journal_prefix: Vec::new(),
                        mirror_confirmed_position,
                    }
                }
            ),
        (any::<u64>(), any::<u64>()).prop_map(|(epoch, replayed_position)| {
            HandoffFrame::Complete {
                epoch,
                replayed_position,
                mirror_receipt: None,
            }
        }),
        (any::<u64>(), arb_refusal())
            .prop_map(|(epoch, reason)| HandoffFrame::Refuse { epoch, reason }),
        Just(HandoffFrame::Ping),
        Just(HandoffFrame::Pong),
    ]
}

proptest! {
    #[test]
    fn is_native_module_detects_elf_magic_exclusively(
        tail in proptest::collection::vec(any::<u8>(), 0..64),
        raw in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let mut elf_bytes = b"\x7fELF".to_vec();
        elf_bytes.extend_from_slice(&tail);
        prop_assert!(is_native_module(&elf_bytes));

        let mut wasm_bytes = b"\0asm".to_vec();
        wasm_bytes.extend_from_slice(&tail);
        prop_assert!(!is_native_module(&wasm_bytes));

        prop_assert_eq!(is_native_module(&raw), raw.starts_with(b"\x7fELF"));
        prop_assert!(!is_native_module(&[]));
        prop_assert!(!is_native_module(b"\x7fEL"));
    }

    #[test]
    fn handoff_frame_json_roundtrip_and_max_frame_bound(frame in arb_frame()) {
        prop_assert_eq!(MAX_HANDOFF_FRAME_BYTES, 64 * 1024 * 1024);

        let Ok(encoded) = serde_json::to_string(&frame) else {
            return Err(TestCaseError::fail("HandoffFrame serialization failed"));
        };
        let Ok(decoded) = serde_json::from_str::<HandoffFrame>(&encoded) else {
            return Err(TestCaseError::fail("HandoffFrame deserialization failed"));
        };
        prop_assert_eq!(decoded, frame);
    }

    #[test]
    fn native_socket_path_is_deterministic_and_scoped_by_tag(
        tag_a in "[a-z][a-z0-9_-]{1,16}",
        tag_b in "[a-z][a-z0-9_-]{1,16}",
    ) {
        let path_a1 = native_socket_path(&tag_a);
        let path_a2 = native_socket_path(&tag_a);
        prop_assert_eq!(&path_a1, &path_a2);
        prop_assert!(path_a1.file_name().is_some());

        let path_b = native_socket_path(&tag_b);
        if tag_a != tag_b {
            prop_assert_ne!(path_a1, path_b);
        } else {
            prop_assert_eq!(path_a1, path_b);
        }
    }

    #[test]
    fn native_handoff_peer_rejects_non_initiate_and_stale_epochs(
        holder in "[a-z][a-z0-9_-]{1,20}",
        replayed_position in any::<u64>(),
    ) {
        let mut peer = NativeHandoffPeer::new(holder.clone());
        prop_assert!(peer.core().is_none());

        for non_init in [
            HandoffFrame::Ping,
            HandoffFrame::Pong,
            HandoffFrame::Complete {
                epoch: 1,
                replayed_position,
                mirror_receipt: None,
            },
            HandoffFrame::Refuse {
                epoch: 1,
                reason: HandoffRefusal::StaleEpoch { current_epoch: 1 },
            },
        ] {
            let reply = peer.handle_initiate(&non_init, replayed_position, None);
            let is_bad_prefix = matches!(
                reply,
                HandoffFrame::Refuse {
                    epoch: 0,
                    reason: HandoffRefusal::BadPrefix { .. }
                }
            );
            prop_assert!(is_bad_prefix);
            prop_assert!(peer.core().is_none());
        }

        let stale = HandoffFrame::Initiate {
            to_holder: holder,
            epoch: 0,
            expires_at_ms: None,
            journal_prefix: Vec::new(),
            mirror_confirmed_position: None,
        };
        let reply = peer.handle_initiate(&stale, replayed_position, None);
        let is_stale = matches!(
            reply,
            HandoffFrame::Refuse {
                epoch: 0,
                reason: HandoffRefusal::StaleEpoch { current_epoch: 0 }
            }
        );
        prop_assert!(is_stale);
    }
}
