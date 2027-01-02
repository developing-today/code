//! Edge property-based tests for `id_worlds::world::native_handoff`.

use id_worlds::world::{
    HandoffFrame, HandoffRefusal, NativeTransportError, native_socket_path,
};
use proptest::prelude::*;

fn tag_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,24}"
}

fn msg_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 _.:-]{1,48}"
}

fn refusal_strategy() -> impl Strategy<Value = HandoffRefusal> {
    prop_oneof![
        any::<u64>().prop_map(|current_epoch| HandoffRefusal::StaleEpoch { current_epoch }),
        (any::<u64>(), any::<u64>(), any::<u64>()).prop_map(
            |(replayed_position, target_position, outgoing_epoch)| HandoffRefusal::BarrierPending {
                replayed_position,
                target_position,
                outgoing_epoch,
            }
        ),
        msg_strategy().prop_map(|error| HandoffRefusal::BadPrefix { error }),
    ]
}

proptest! {
    #[test]
    fn handoff_frame_wire_serde_roundtrip_and_deny_unknown_fields(
        to_holder in tag_strategy(),
        epoch in any::<u64>(),
        expires_at_ms in prop::option::of(any::<u64>()),
        mirror_confirmed_position in prop::option::of(any::<u64>()),
        replayed_position in any::<u64>(),
        refusal in refusal_strategy(),
    ) {
        let frames = [
            HandoffFrame::Initiate {
                to_holder,
                epoch,
                expires_at_ms,
                mirror_confirmed_position,
                journal_prefix: Vec::new(),
            },
            HandoffFrame::Complete {
                epoch,
                replayed_position,
                mirror_receipt: None,
            },
            HandoffFrame::Refuse {
                epoch,
                reason: refusal,
            },
            HandoffFrame::Ping,
            HandoffFrame::Pong,
        ];

        for frame in &frames {
            let encoded = serde_json::to_string(frame);
            prop_assert!(encoded.is_ok());
            if let Ok(json) = encoded {
                let decoded: Result<HandoffFrame, _> = serde_json::from_str(&json);
                prop_assert!(decoded.is_ok());
                if let Ok(roundtripped) = decoded {
                    prop_assert_eq!(&roundtripped, frame);
                }
            }
        }

        let extra_field = r#"{"frame":"complete","epoch":1,"replayed_position":2,"mirror_receipt":null,"unexpected":true}"#;
        let rejected: Result<HandoffFrame, _> = serde_json::from_str(extra_field);
        prop_assert!(rejected.is_err());
    }

    #[test]
    fn native_transport_error_display_and_equality(msg in msg_strategy()) {
        let gone = NativeTransportError::PeerGone;
        let part = NativeTransportError::Partitioned;
        let io_err = NativeTransportError::Io(msg.clone());
        let proto_err = NativeTransportError::Protocol(msg.clone());

        prop_assert_ne!(gone.clone(), part.clone());
        prop_assert_ne!(io_err.clone(), proto_err.clone());
        prop_assert!(!gone.to_string().is_empty());
        prop_assert!(!part.to_string().is_empty());
        prop_assert!(io_err.to_string().contains(&msg));
        prop_assert!(proto_err.to_string().contains(&msg));
    }

    #[test]
    fn native_socket_path_embeds_tag_pid_and_sock_extension(tag in tag_strategy()) {
        let path = native_socket_path(&tag);
        prop_assert!(path.starts_with(std::env::temp_dir()));
        prop_assert_eq!(path.extension().and_then(|ext| ext.to_str()), Some("sock"));
        let file_name = path.file_name().and_then(|n| n.to_str());
        prop_assert!(file_name.is_some());
        if let Some(name) = file_name {
            let pid_str = std::process::id().to_string();
            prop_assert!(name.contains(&tag));
            prop_assert!(name.contains(&pid_str));
        }
    }
}
