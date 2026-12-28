//! Property-based tests for `id_worlds::world::native_handoff` (`HandoffFrame`, `HandoffRefusal`, `NativeLink`, `NativeHandoffPeer`, `native_socket_path`).

use std::os::unix::net::UnixStream;

use id_worlds::world::MirrorPositionReceipt;
use id_worlds::world::native_handoff::{
    HandoffFrame, HandoffRefusal, NativeHandoffPeer, NativeLink, NativeTransportError,
    native_socket_path,
};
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
            },
        ),
        "[a-zA-Z0-9 _:-]{0,48}".prop_map(|error| HandoffRefusal::BadPrefix { error }),
    ]
}

fn arb_receipt() -> impl Strategy<Value = MirrorPositionReceipt> {
    (any::<u64>(), any::<u64>(), "[a-zA-Z0-9_-]{1,24}").prop_map(|(position, epoch, writer)| {
        MirrorPositionReceipt {
            position,
            epoch,
            writer,
        }
    })
}

fn arb_frame() -> impl Strategy<Value = HandoffFrame> {
    prop_oneof![
        (
            "[a-zA-Z0-9_-]{1,24}",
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
                },
            ),
        (any::<u64>(), any::<u64>(), prop::option::of(arb_receipt())).prop_map(
            |(epoch, replayed_position, mirror_receipt)| HandoffFrame::Complete {
                epoch,
                replayed_position,
                mirror_receipt,
            },
        ),
        (any::<u64>(), arb_refusal())
            .prop_map(|(epoch, reason)| HandoffFrame::Refuse { epoch, reason }),
        Just(HandoffFrame::Ping),
        Just(HandoffFrame::Pong),
    ]
}

proptest! {
    #[test]
    fn handoff_refusal_json_roundtrip_and_unknown_field_rejection(refusal in arb_refusal()) {
        let json = serde_json::to_string(&refusal)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: HandoffRefusal = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, refusal);

        let with_extra = r#"{"refusal":"stale_epoch","current_epoch":2,"extra":true}"#;
        prop_assert!(serde_json::from_str::<HandoffRefusal>(with_extra).is_err());
    }

    #[test]
    fn handoff_frame_json_roundtrip_for_all_variants(frame in arb_frame()) {
        let json = serde_json::to_string(&frame)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: HandoffFrame = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, frame);
    }

    #[test]
    fn native_link_unix_pair_frame_roundtrip(frame in arb_frame()) {
        let (a, b) = UnixStream::pair()
            .map_err(|err| TestCaseError::fail(format!("UnixStream::pair failed: {err}")))?;
        let mut sender = NativeLink::from_stream(a)
            .map_err(|err| TestCaseError::fail(format!("from_stream sender failed: {err}")))?;
        let mut receiver = NativeLink::from_stream(b)
            .map_err(|err| TestCaseError::fail(format!("from_stream receiver failed: {err}")))?;

        sender
            .send(&frame)
            .map_err(|err| TestCaseError::fail(format!("send failed: {err}")))?;
        let got = receiver
            .recv()
            .map_err(|err| TestCaseError::fail(format!("recv failed: {err}")))?;
        prop_assert_eq!(got, frame);
    }

    #[test]
    fn native_link_partition_and_eof_error_classification(msg in "[a-zA-Z0-9 _-]{1,32}") {
        let (a, b) = UnixStream::pair()
            .map_err(|err| TestCaseError::fail(format!("UnixStream::pair failed: {err}")))?;
        let mut link_a = NativeLink::from_stream(a)
            .map_err(|err| TestCaseError::fail(format!("from_stream failed: {err}")))?;
        drop(b);
        prop_assert_eq!(link_a.recv(), Err(NativeTransportError::PeerGone));

        let (c, _d) = UnixStream::pair()
            .map_err(|err| TestCaseError::fail(format!("UnixStream::pair failed: {err}")))?;
        let mut link_c = NativeLink::from_stream(c)
            .map_err(|err| TestCaseError::fail(format!("from_stream failed: {err}")))?;
        link_c.partition();
        prop_assert_eq!(link_c.send(&HandoffFrame::Ping), Err(NativeTransportError::Partitioned));
        prop_assert_eq!(link_c.recv(), Err(NativeTransportError::Partitioned));

        let io_err = NativeTransportError::Io(msg.clone());
        let proto_err = NativeTransportError::Protocol(msg);
        prop_assert!(!NativeTransportError::PeerGone.to_string().is_empty());
        prop_assert!(!NativeTransportError::Partitioned.to_string().is_empty());
        prop_assert_ne!(io_err.to_string(), proto_err.to_string());
    }

    #[test]
    fn native_handoff_peer_rejects_non_initiate_and_completes_empty_prefix(
        holder in "[a-zA-Z0-9_-]{1,24}",
        epoch in 1u64..=10_000,
        replayed_position in 0u64..=10_000,
    ) {
        let mut peer = NativeHandoffPeer::new(holder.clone());
        prop_assert!(peer.core().is_none());

        let refused = peer.handle_initiate(&HandoffFrame::Ping, replayed_position, None);
        match refused {
            HandoffFrame::Refuse {
                epoch: 0,
                reason: HandoffRefusal::BadPrefix { .. },
            } => {}
            other => return Err(TestCaseError::fail(format!("expected BadPrefix refusal, got {other:?}"))),
        }
        prop_assert!(peer.core().is_none());

        let init = HandoffFrame::Initiate {
            to_holder: holder,
            epoch,
            expires_at_ms: None,
            journal_prefix: Vec::new(),
            mirror_confirmed_position: None,
        };
        let reply = peer.handle_initiate(&init, replayed_position, None);
        prop_assert_eq!(
            reply,
            HandoffFrame::Complete {
                epoch,
                replayed_position,
                mirror_receipt: None,
            }
        );
        prop_assert!(peer.core().is_some());
    }

    #[test]
    fn native_socket_path_contains_tag_pid_and_sock_extension(tag in "[a-zA-Z0-9_-]{1,24}") {
        let path = native_socket_path(&tag);
        let temp_dir = std::env::temp_dir();
        prop_assert_eq!(path.parent(), Some(temp_dir.as_path()));
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| TestCaseError::fail("non-utf8 socket filename"))?;
        let pid_str = std::process::id().to_string();
        prop_assert!(file_name.starts_with("id-worlds-native-handoff-"));
        prop_assert!(file_name.contains(&tag));
        prop_assert!(file_name.contains(&pid_str));
        prop_assert!(file_name.ends_with(".sock"));
    }
}
