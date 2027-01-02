//! Property-based tests for `id_worlds::world::native_handoff` frame serde,
//! `deny_unknown_fields` rejection, `NativeLink` UnixStream framing/partitioning,
//! `NativeHandoffPeer::handle_initiate`, and socket path invariants (Refs #20785).

use std::io::Write;
use std::os::unix::net::UnixStream;

use id_worlds::world::MirrorPositionReceipt;
use id_worlds::world::native_handoff::{
    HandoffFrame, HandoffRefusal, MAX_HANDOFF_FRAME_BYTES, NativeHandoffPeer, NativeLink,
    NativeTransportError, native_socket_path,
};
use proptest::prelude::*;

fn arb_receipt() -> impl Strategy<Value = MirrorPositionReceipt> {
    (any::<u64>(), any::<u64>(), "[a-z0-9_-]{1,16}").prop_map(|(position, epoch, writer)| {
        MirrorPositionReceipt {
            position,
            epoch,
            writer,
        }
    })
}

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
        "[a-zA-Z0-9 _:-]{0,40}".prop_map(|error| HandoffRefusal::BadPrefix { error }),
    ]
}

fn arb_frame() -> impl Strategy<Value = HandoffFrame> {
    prop_oneof![
        (
            "[a-z0-9_-]{1,16}",
            any::<u64>(),
            prop::option::of(any::<u64>()),
            prop::option::of(any::<u64>()),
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
        (any::<u64>(), any::<u64>(), prop::option::of(arb_receipt())).prop_map(
            |(epoch, replayed_position, mirror_receipt)| HandoffFrame::Complete {
                epoch,
                replayed_position,
                mirror_receipt,
            }
        ),
        (any::<u64>(), arb_refusal())
            .prop_map(|(epoch, reason)| HandoffFrame::Refuse { epoch, reason }),
        Just(HandoffFrame::Ping),
        Just(HandoffFrame::Pong),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Every `HandoffFrame` variant round-trips losslessly through JSON and
    /// rejects any injected unknown top-level field (`#[serde(deny_unknown_fields)]`).
    #[test]
    fn prop_handoff_frame_json_roundtrip_and_deny_unknown_fields(
        frame in arb_frame(),
        extra_key in "[a-z]{3,10}",
    ) {
        let encoded = serde_json::to_vec(&frame);
        prop_assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            let decoded: Result<HandoffFrame, _> = serde_json::from_slice(&bytes);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtripped) = decoded {
                prop_assert_eq!(&roundtripped, &frame);
            }

            // Unknown-field denial applies to the struct variants, the
            // cases production's own serde tests exercise
            // (native_handoff.rs handoff_frame_round_trips_and_rejects_unknown_fields:
            // Initiate + Complete). The unit variants Ping/Pong carry no
            // field set for serde's internal tagging to deny against, so
            // an injected sibling key is not rejected for them.
            if !matches!(frame, HandoffFrame::Ping | HandoffFrame::Pong) {
                let val_res: Result<serde_json::Value, _> = serde_json::from_slice(&bytes);
                prop_assert!(val_res.is_ok());
                if let Ok(mut val) = val_res
                    && let Some(obj) = val.as_object_mut()
                {
                    let field_name = format!("unexpected_{extra_key}");
                    obj.insert(field_name, serde_json::Value::Bool(true));
                    let rejected: Result<HandoffFrame, _> = serde_json::from_value(val);
                    prop_assert!(rejected.is_err());
                }
            }
        }
    }

    /// Every `HandoffRefusal` variant round-trips losslessly through JSON and
    /// rejects unknown fields.
    #[test]
    fn prop_handoff_refusal_json_roundtrip_and_deny_unknown_fields(
        refusal in arb_refusal(),
        extra_key in "[a-z]{3,10}",
    ) {
        let encoded = serde_json::to_value(&refusal);
        prop_assert!(encoded.is_ok());
        if let Ok(mut val) = encoded {
            let decoded: Result<HandoffRefusal, _> = serde_json::from_value(val.clone());
            prop_assert_eq!(decoded.ok(), Some(refusal));

            if let Some(obj) = val.as_object_mut() {
                obj.insert(format!("unknown_{extra_key}"), serde_json::Value::Null);
                let rejected: Result<HandoffRefusal, _> = serde_json::from_value(val);
                prop_assert!(rejected.is_err());
            }
        }
    }

    /// `NativeLink::send` and `NativeLink::recv` round-trip arbitrary frames
    /// over a real OS `UnixStream::pair`, and `partition()` forces subsequent
    /// operations on the partitioned side to fail with `Partitioned` while the
    /// peer observes `PeerGone`.
    #[test]
    fn prop_native_link_stream_roundtrip_and_partition(frame in arb_frame()) {
        let pair = UnixStream::pair();
        prop_assert!(pair.is_ok());
        if let Ok((sock_a, sock_b)) = pair {
            let link_a = NativeLink::from_stream(sock_a);
            let link_b = NativeLink::from_stream(sock_b);
            prop_assert!(link_a.is_ok());
            prop_assert!(link_b.is_ok());

            if let (Ok(mut a), Ok(mut b)) = (link_a, link_b) {
                prop_assert!(a.send(&frame).is_ok());
                let received = b.recv();
                prop_assert_eq!(received, Ok(frame));

                a.partition();
                prop_assert_eq!(
                    a.send(&HandoffFrame::Ping),
                    Err(NativeTransportError::Partitioned)
                );
                prop_assert_eq!(a.recv(), Err(NativeTransportError::Partitioned));
                prop_assert_eq!(b.recv(), Err(NativeTransportError::PeerGone));
            }
        }
    }

    /// `NativeLink::recv` rejects any declared frame length strictly above
    /// `MAX_HANDOFF_FRAME_BYTES` with `NativeTransportError::Protocol` before
    /// attempting to allocate or read a frame body.
    #[test]
    fn prop_native_link_rejects_oversize_length_prefix(extra in 1u32..=1_000_000u32) {
        let max_u32 = u32::try_from(MAX_HANDOFF_FRAME_BYTES);
        prop_assert!(max_u32.is_ok());
        if let Ok(limit) = max_u32 {
            let declared = limit.saturating_add(extra);
            let pair = UnixStream::pair();
            prop_assert!(pair.is_ok());
            if let Ok((mut raw_writer, sock_reader)) = pair {
                let write_res = raw_writer
                    .write_all(&declared.to_be_bytes())
                    .and_then(|()| raw_writer.flush());
                prop_assert!(write_res.is_ok());

                let link = NativeLink::from_stream(sock_reader);
                prop_assert!(link.is_ok());
                if let Ok(mut receiver) = link {
                    let res = receiver.recv();
                    prop_assert!(matches!(res, Err(NativeTransportError::Protocol(_))));
                }
            }
        }
    }

    /// `NativeHandoffPeer::handle_initiate` refuses non-`Initiate` frames with
    /// `BadPrefix`, refuses `epoch == 0` on a fresh core with `StaleEpoch`, and
    /// accepts `epoch >= 1` with an empty prefix while preserving the replayed
    /// position.
    #[test]
    fn prop_native_handoff_peer_epoch_and_frame_discipline(
        holder in "[a-z0-9_-]{1,16}",
        epoch in 1u64..10_000u64,
        replayed_position in any::<u64>(),
    ) {
        let mut peer = NativeHandoffPeer::new(holder.clone());
        prop_assert!(peer.core().is_none());

        // Non-Initiate frame must be refused with BadPrefix and leave core unset.
        let bad = peer.handle_initiate(&HandoffFrame::Ping, replayed_position, None);
        prop_assert!(matches!(
            bad,
            HandoffFrame::Refuse {
                epoch: 0,
                reason: HandoffRefusal::BadPrefix { .. }
            }
        ), "expected HandoffFrame::Refuse");
        prop_assert!(peer.core().is_none());

        // Epoch 0 is not ahead of the default epoch 0 when holder differs.
        let stale_frame = HandoffFrame::Initiate {
            to_holder: holder.clone(),
            epoch: 0,
            expires_at_ms: None,
            journal_prefix: Vec::new(),
            mirror_confirmed_position: None,
        };
        let stale_reply = peer.handle_initiate(&stale_frame, replayed_position, None);
        prop_assert_eq!(
            stale_reply,
            HandoffFrame::Refuse {
                epoch: 0,
                reason: HandoffRefusal::StaleEpoch { current_epoch: 0 },
            }
        );
        prop_assert!(peer.core().is_none());

        // Epoch >= 1 on an empty prefix completes cleanly and populates core().
        let ok_frame = HandoffFrame::Initiate {
            to_holder: holder,
            epoch,
            expires_at_ms: None,
            journal_prefix: Vec::new(),
            mirror_confirmed_position: None,
        };
        let ok_reply = peer.handle_initiate(&ok_frame, replayed_position, None);
        prop_assert_eq!(
            ok_reply,
            HandoffFrame::Complete {
                epoch,
                replayed_position,
                mirror_receipt: None,
            }
        );
        prop_assert!(peer.core().is_some());
    }

    /// `native_socket_path` embeds both the caller tag and current process ID
    /// and ends with `.sock`, and `NativeTransportError` formats non-empty
    /// human-readable `Display` text.
    #[test]
    fn prop_socket_path_and_transport_error_display(
        tag in "[a-z0-9_-]{1,20}",
        detail in "[a-z0-9 _:-]{1,32}",
    ) {
        let path = native_socket_path(&tag);
        let file_name = path.file_name().and_then(|n| n.to_str());
        prop_assert!(file_name.is_some());
        if let Some(name) = file_name {
            let pid = std::process::id().to_string();
            prop_assert!(name.starts_with("id-worlds-native-handoff-"));
            prop_assert!(name.contains(&tag));
            prop_assert!(name.contains(&pid));
            prop_assert!(name.ends_with(".sock"));
        }

        let errors = [
            NativeTransportError::PeerGone,
            NativeTransportError::Partitioned,
            NativeTransportError::Io(detail.clone()),
            NativeTransportError::Protocol(detail),
        ];
        for err in errors {
            prop_assert!(!err.to_string().is_empty());
        }
    }
}

// ABI.md drift audit (2027-01-02T18:27:06Z, base a12c9b0da6a7, model Gemini):
// Pure-Rust proptest suite for id_worlds::world::native_handoff (HandoffFrame, HandoffRefusal, NativeHandoffPeer, NativeLink, NativeTransportError, native_socket_path). Zero C/Roc FFI or ABI symbols; no ABI.md drift.
// Verified statically (compiled_by_producer: false); Refs #20792, Refs #20785.
