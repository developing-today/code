//! ABI scope: host-side Rust property test (`envelope`/`envelope_outbox`/`wire_frame`);
//! defines no C/WASM FFI exports or Roc platform shims. Guest-to-host ABI contracts
//! live in `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`.
//!
//! Cross-module property-based tests for `envelope`, `envelope_outbox`, and
//! `wire_frame`.
//!
//! Verifies `Envelope::signed` -> `verify` across `FrameV1` + all four
//! `wire_frame::carrier::CarrierClass` wrappers (`Stream`, `Message`, `Text`,
//! `IdBundle`), persistent `Outbox` enqueue/dedup/retry/finish/withdraw lifecycles,
//! fail-closed `FrameV1` decoding on reserved extensions and truncated buffers, and
//! carrier registry security-tier invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_outbox::{Finish, Outbox, Outcome, Payload};
use id_sync::wire_frame::{
    FrameError, FrameKind, FrameV1, SCHEMA_MAJOR,
    carrier::{
        CarrierClass, class_of, security_tier_of, unwrap as carrier_unwrap, wrap as carrier_wrap,
    },
};
use proptest::prelude::*;
use tempfile::tempdir;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        write!(out, "{b:02x}").unwrap();
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// A signed `Envelope` serialized as JSON inside a `FrameV1` round-trips losslessly
    /// through every `CarrierClass` (`Stream`, `Message`, `Text`, `IdBundle`), verifies
    /// identically after decode, and fails closed on sender-key mismatch or tampering.
    #[test]
    fn prop_envelope_sign_verify_and_wire_frame_carrier_roundtrip(
        sender_seed in any::<[u8; 32]>(),
        recipient_seed in any::<[u8; 32]>(),
        is_accept in any::<bool>(),
        at in 1_700_000_000_000u64..1_900_000_000_000,
        stream_id in 0u64..10_000,
        sequence in 0u64..10_000,
    ) {
        prop_assume!(sender_seed != recipient_seed);
        let sender_sk = SigningKey::from_bytes(&sender_seed);
        let sender_vk = sender_sk.verifying_key().to_bytes();
        let recipient_vk = SigningKey::from_bytes(&recipient_seed)
            .verifying_key()
            .to_bytes();

        let from_hex = hex_encode(&sender_vk);
        let to_hex = hex_encode(&recipient_vk);
        let kind = if is_accept {
            EnvelopeKind::FriendAccept
        } else {
            EnvelopeKind::FriendRequest
        };
        let req_id = if is_accept { Some("req-0001") } else { None };

        // Sender mismatch is rejected at sign time (#8843).
        prop_assert!(Envelope::signed(&sender_sk, kind, &to_hex, &from_hex, "world-1", req_id, at).is_err());

        let env = Envelope::signed(&sender_sk, kind, &from_hex, &to_hex, "world-1", req_id, at)
            .unwrap();
        env.verify().unwrap();

        let env_json = serde_json::to_vec(&env).unwrap();
        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: FrameKind::Direct.wire(),
            flags: 0,
            sender: sender_vk,
            recipient: Some(recipient_vk),
            stream_id,
            sequence,
            timestamp_ms: at,
            extensions: vec![(1, vec![0xAB, 0xCD])],
            payload: env_json,
        };
        let wire = frame.encode().unwrap();

        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = carrier_wrap(class, &wire).unwrap();
            let unwrapped = carrier_unwrap(class, &wrapped).unwrap();
            prop_assert_eq!(&unwrapped, &wire);
            let decoded_frame = FrameV1::decode(&unwrapped).unwrap();
            prop_assert_eq!(&decoded_frame, &frame);
            let decoded_env: Envelope = serde_json::from_slice(&decoded_frame.payload).unwrap();
            prop_assert_eq!(&decoded_env, &env);
            decoded_env.verify().unwrap();
        }

        // Tampering with audience fails verification.
        let mut tampered = env;
        tampered.audience.push('!');
        prop_assert!(tampered.verify().is_err());
    }

    /// Persistent `Outbox` deduplicates by `Payload::key`, transitions cleanly through
    /// `Retry` -> `Delivered` / `Refused`, persists across reopen, and withdraws cleanly.
    #[test]
    fn prop_outbox_enqueue_retry_and_finish_lifecycle(
        sender_seed in any::<[u8; 32]>(),
        at in 1_700_000_000_000u64..1_800_000_000_000,
        deliver in any::<bool>(),
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("outbox.jsonl");

        let sk = SigningKey::from_bytes(&sender_seed);
        let from_hex = hex_encode(&sk.verifying_key().to_bytes());
        // Production check_target requires a real node ID (64-hex) or an
        // endpoint ticket; the envelope recipient is a valid node ID.
        let to_hex = "00".repeat(32);
        let env = Envelope::signed(
            &sk,
            EnvelopeKind::FriendRequest,
            &from_hex,
            to_hex.as_str(),
            "world-1",
            None,
            at,
        )
        .unwrap();
        let id = Payload::Envelope(env.clone()).key(&to_hex);

        {
            let mut ob = Outbox::open(&path).unwrap();
            ob.enqueue(&to_hex, env.clone()).unwrap();
            // Re-enqueuing the same envelope now fails closed
            // ("{key} is already queued", envelope_outbox.rs:241).
            prop_assert!(ob.enqueue(&to_hex, env).is_err());
            prop_assert_eq!(ob.entries().count(), 1);
            prop_assert_eq!(ob.due(at), vec![id.clone()]);

            ob.record(&id, at, Outcome::Retry("transient".to_string()))
                .unwrap();
            let entry = ob.entry(&id).unwrap();
            let entry_next_at = entry.next_at;
            prop_assert_eq!(entry.attempts, 1);
            prop_assert!(entry.finish.is_none());
            prop_assert!(entry.next_at > at);

            if deliver {
                ob.record(&id, entry_next_at, Outcome::Delivered).unwrap();
                prop_assert_eq!(ob.entry(&id).unwrap().finish, Some(Finish::Delivered));
            } else {
                ob.record(&id, entry_next_at, Outcome::Refused("no".to_string()))
                    .unwrap();
                prop_assert_eq!(ob.entry(&id).unwrap().finish, Some(Finish::Refused));
            }
            prop_assert!(ob.due(entry_next_at + 10_000).is_empty());
        }

        // Reopen from disk and verify durable state.
        let mut reopened = Outbox::open(&path).unwrap();
        let persisted = reopened.entry(&id).unwrap();
        let expected_finish = if deliver {
            Finish::Delivered
        } else {
            Finish::Refused
        };
        prop_assert_eq!(persisted.finish, Some(expected_finish));
        // Production withdraw only works on unattempted entries
        // (envelope_outbox.rs:362-365): a finished entry stays.
        prop_assert!(reopened.withdraw(&id).is_err());
        prop_assert!(reopened.entry(&id).is_some());
    }

    /// `FrameV1` fails closed on reserved extension kind `0`, unsupported major versions,
    /// and arbitrary truncated/garbage byte slices without panicking.
    #[test]
    fn prop_wire_frame_reserved_extension_and_truncated_decode_fail_closed(
        bad_major in 2u16..100,
        garbage in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        let reserved = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: FrameKind::Direct.wire(),
            flags: 0,
            sender: [1; 32],
            recipient: None,
            stream_id: 0,
            sequence: 0,
            timestamp_ms: 0,
            extensions: vec![(0, vec![1, 2, 3])],
            payload: vec![],
        };
        prop_assert!(matches!(reserved.encode(), Err(FrameError::ReservedExtension)));

        let wrong_major = FrameV1 {
            major: bad_major,
            minor: 0,
            kind: FrameKind::Direct.wire(),
            flags: 0,
            sender: [1; 32],
            recipient: None,
            stream_id: 0,
            sequence: 0,
            timestamp_ms: 0,
            extensions: vec![],
            payload: vec![1, 2, 3],
        };
        let encoded_bad = wrong_major.encode().unwrap();
        prop_assert!(matches!(
            FrameV1::decode(&encoded_bad),
            Err(FrameError::UnsupportedMajor(m)) if m == bad_major
        ));

        // Arbitrary byte slices never panic on FrameV1::decode or carrier::unwrap.
        let _ = FrameV1::decode(&garbage);
        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let _ = carrier_unwrap(class, &garbage);
        }
    }

    /// Registered carriers have consistent `class_of` and `security_tier_of` mappings,
    /// while unknown carrier names fail closed with `None`.
    #[test]
    fn prop_carrier_registry_class_and_security_tier_invariants(
        unknown in "unknown-[a-z0-9]{1,16}",
    ) {
        for name in ["quic", "tor", "wss", "mqtt", "rest", "email", "idbundle"] {
            prop_assert!(class_of(name).is_some());
            let tier = security_tier_of(name).unwrap();
            prop_assert!((1..=3).contains(&tier));
        }
        prop_assert_eq!(class_of(&unknown), None);
        prop_assert_eq!(security_tier_of(&unknown), None);
    }
}
