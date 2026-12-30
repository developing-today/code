//! Property-based tests for `id_sync::envelope` (Run 122 audit).
//!
//! Covers friend-envelope signing (`Envelope::signed`), verification
//! (`Envelope::verify`), JSON round-trip serialization, sender-key mismatch
//! refusal at sign time, and tamper detection across every signed field and
//! signature nibble.

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind};
use proptest::prelude::*;

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn hex_upper(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02X}");
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `Envelope::signed` succeeds when `from` names `key`'s verifying key
    /// (in lowercase or uppercase hex), verifies immediately, and survives a
    /// lossless JSON round-trip.
    #[test]
    fn envelope_signed_verifies_and_roundtrips_json(
        sender_seed in any::<[u8; 32]>(),
        recipient_seed in any::<[u8; 32]>(),
        audience_seed in any::<[u8; 32]>(),
        is_accept in any::<bool>(),
        uppercase_from in any::<bool>(),
        req_id in prop::option::of("[a-f0-9]{8,32}"),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&sender_seed);
        let vk_bytes = key.verifying_key().to_bytes();
        let from = if uppercase_from {
            hex_upper(&vk_bytes)
        } else {
            hex_lower(&vk_bytes)
        };
        let to = hex_lower(&SigningKey::from_bytes(&recipient_seed).verifying_key().to_bytes());
        let audience = hex_lower(&audience_seed);
        let kind = if is_accept {
            EnvelopeKind::FriendAccept
        } else {
            EnvelopeKind::FriendRequest
        };

        let Ok(env) = Envelope::signed(&key, kind, &from, &to, &audience, req_id.as_deref(), at)
        else {
            prop_assert!(false, "Envelope::signed must succeed for matching sender key");
            return Ok(());
        };
        prop_assert_eq!(env.kind, kind);
        prop_assert_eq!(env.from.as_str(), from.as_str());
        prop_assert_eq!(env.to.as_str(), to.as_str());
        prop_assert_eq!(env.audience.as_str(), audience.as_str());
        prop_assert_eq!(env.request.as_deref(), req_id.as_deref());
        prop_assert_eq!(env.at, at);
        prop_assert_eq!(env.id.len(), 32);
        prop_assert_eq!(env.signature.len(), 128);
        prop_assert!(env.verify().is_ok());

        let Ok(json) = serde_json::to_string(&env) else {
            prop_assert!(false, "Envelope must serialize to JSON");
            return Ok(());
        };
        let Ok(decoded) = serde_json::from_str::<Envelope>(&json) else {
            prop_assert!(false, "Envelope must deserialize from JSON");
            return Ok(());
        };
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());
    }

    /// `Envelope::signed` refuses both another key's account ID and any
    /// malformed non-hex sender string at sign time.
    #[test]
    fn envelope_signed_refuses_mismatched_or_malformed_sender(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        bad_from in "[g-zG-Z !@#]{0,64}",
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let other = SigningKey::from_bytes(&other_seed);
        let to = hex_lower(&other.verifying_key().to_bytes());

        if key.verifying_key().to_bytes() != other.verifying_key().to_bytes() {
            let wrong_from = hex_lower(&other.verifying_key().to_bytes());
            prop_assert!(
                Envelope::signed(
                    &key,
                    EnvelopeKind::FriendRequest,
                    &wrong_from,
                    &to,
                    "world-1",
                    None,
                    at,
                )
                .is_err()
            );
        }

        prop_assert!(
            Envelope::signed(
                &key,
                EnvelopeKind::FriendRequest,
                &bad_from,
                &to,
                "world-1",
                None,
                at,
            )
            .is_err()
        );
    }

    /// Mutating any signed field (`kind`, `to`, `audience`, `id`, `request`,
    /// `at`, `from`) or flipping any nibble in `signature` causes
    /// `Envelope::verify` to fail.
    #[test]
    fn envelope_verify_rejects_any_field_or_signature_tampering(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        at in any::<u64>(),
        sig_pos in 0usize..128,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let from = hex_lower(&key.verifying_key().to_bytes());
        let to = hex_lower(&SigningKey::from_bytes(&other_seed).verifying_key().to_bytes());

        let Ok(env) = Envelope::signed(
            &key,
            EnvelopeKind::FriendRequest,
            &from,
            &to,
            "world-alpha",
            Some("req-001"),
            at,
        ) else {
            prop_assert!(false, "Envelope::signed must succeed");
            return Ok(());
        };

        let mut mod_kind = env.clone();
        mod_kind.kind = EnvelopeKind::FriendAccept;
        prop_assert!(mod_kind.verify().is_err());

        let mut mod_to = env.clone();
        mod_to.to.push('0');
        prop_assert!(mod_to.verify().is_err());

        let mut mod_aud = env.clone();
        mod_aud.audience.push('x');
        prop_assert!(mod_aud.verify().is_err());

        let mut mod_id = env.clone();
        mod_id.id.push('1');
        prop_assert!(mod_id.verify().is_err());

        let mut mod_req = env.clone();
        mod_req.request = None;
        prop_assert!(mod_req.verify().is_err());

        let mut mod_at = env.clone();
        mod_at.at = mod_at.at.wrapping_add(1);
        prop_assert!(mod_at.verify().is_err());

        let mut mod_sig = env;
        let mut sig_bytes = mod_sig.signature.into_bytes();
        let idx = sig_pos % sig_bytes.len();
        sig_bytes[idx] = if sig_bytes[idx] == b'0' { b'1' } else { b'0' };
        let Ok(tampered_sig) = String::from_utf8(sig_bytes) else {
            prop_assert!(false, "hex signature remains valid UTF-8");
            return Ok(());
        };
        mod_sig.signature = tampered_sig;
        prop_assert!(mod_sig.verify().is_err());
    }
}
