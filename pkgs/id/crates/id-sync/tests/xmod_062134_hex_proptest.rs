//! Complementary property-based audit tests exercising [`id_sync`]'s internal
//! `hex` codec (`hex_encode` and `hex_to_array`) through public wire types.
//!
//! Covers:
//! - Lowercase 128-char hex formatting and injectivity via [`Sig64`]'s `Debug`
//!   representation.
//! - Rejection of `#2517` non-canonical `+`-prefixed hex, whitespace, non-hex
//!   characters, and wrong lengths in `hex_to_array::<32>` (`Envelope::signed`
//!   and `Envelope::verify`) and `hex_to_array::<64>` (`Envelope::verify`).
//! - Lowercase output invariant for `Envelope` `id` (32 chars) and `signature`
//!   (128 chars), plus JSON round-trip preservation.
//! - Mixed-case `hex_to_array::<64>` acceptance on `Envelope::signature` vs.
//!   single-nibble tamper rejection.
//!
//! Refs #4406, #2517.

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::Sig64;
use id_sync::envelope::{Envelope, EnvelopeKind};
use proptest::prelude::*;

fn lower_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn flip_first_hex_nibble(hex: &str) -> String {
    let mut chars = hex.chars();
    let flipped = match chars.next() {
        Some('0') => '1',
        Some(_) => '0',
        None => return String::new(),
    };
    let mut out = String::with_capacity(hex.len());
    out.push(flipped);
    out.push_str(chars.as_str());
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_sig64_debug_hex_encode_is_lowercase_128_hex_and_injective(
        bytes_a in any::<[u8; 64]>(),
        bytes_b in any::<[u8; 64]>(),
    ) {
        let dbg_a = format!("{:?}", Sig64(bytes_a));
        let expected_a = format!("Sig64({})", lower_hex(&bytes_a));
        prop_assert_eq!(&dbg_a, &expected_a);
        prop_assert_eq!(dbg_a.len(), 6 + 128 + 1);

        let inner = dbg_a
            .strip_prefix("Sig64(")
            .and_then(|s| s.strip_suffix(')'))
            .unwrap_or("");
        prop_assert_eq!(inner.len(), 128);
        prop_assert!(inner.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        let dbg_b = format!("{:?}", Sig64(bytes_b));
        prop_assert_eq!(bytes_a == bytes_b, dbg_a == dbg_b);
    }

    #[test]
    fn prop_envelope_hex_to_array_rejects_plus_sign_whitespace_and_bad_lengths(
        seed in any::<[u8; 32]>(),
        at in any::<u64>(),
        bad_suffix in "[0-9a-f]{0,16}",
    ) {
        let key = SigningKey::from_bytes(&seed);
        let from_hex = lower_hex(&key.verifying_key().to_bytes());

        // Replace leading nibble with '+' (the #2517 u8::from_str_radix trap).
        let plus_from = format!("+{}", from_hex.get(1..).unwrap_or(""));
        prop_assert!(
            Envelope::signed(&key, EnvelopeKind::FriendRequest, &plus_from, "peer", "aud", None, at)
                .is_err()
        );

        // Leading/trailing whitespace is not trimmed by hex_to_array.
        let padded_from = format!(" {from_hex} ");
        prop_assert!(
            Envelope::signed(&key, EnvelopeKind::FriendRequest, &padded_from, "peer", "aud", None, at)
                .is_err()
        );

        // Truncated or overlong hex strings must fail.
        let short_from = from_hex.get(..62).unwrap_or("");
        prop_assert!(
            Envelope::signed(&key, EnvelopeKind::FriendRequest, short_from, "peer", "aud", None, at)
                .is_err()
        );
        let long_from = format!("{from_hex}00{bad_suffix}");
        prop_assert!(
            Envelope::signed(&key, EnvelopeKind::FriendRequest, &long_from, "peer", "aud", None, at)
                .is_err()
        );
    }

    #[test]
    fn prop_envelope_signature_hex_to_array_rejects_non_canonical_plus_and_length_mutations(
        seed in any::<[u8; 32]>(),
        at in any::<u64>(),
        extra_hex in "[0-9a-f]{1,8}",
    ) {
        let key = SigningKey::from_bytes(&seed);
        let from_hex = lower_hex(&key.verifying_key().to_bytes());
        let env_res = Envelope::signed(
            &key,
            EnvelopeKind::FriendRequest,
            &from_hex,
            "peer-b",
            "aud-1",
            None,
            at,
        );
        prop_assert!(env_res.is_ok());

        if let Ok(env) = env_res {
            prop_assert!(env.verify().is_ok());

            let mut plus_sig = env.clone();
            plus_sig.signature = format!("+{}", env.signature.get(1..).unwrap_or(""));
            prop_assert!(plus_sig.verify().is_err());

            let mut short_sig = env.clone();
            short_sig.signature = env.signature.get(..126).unwrap_or("").to_owned();
            prop_assert!(short_sig.verify().is_err());

            let mut long_sig = env.clone();
            long_sig.signature = format!("{}{extra_hex}", env.signature);
            prop_assert!(long_sig.verify().is_err());

            let mut non_hex_sig = env;
            non_hex_sig.signature = format!("g{}", non_hex_sig.signature.get(1..).unwrap_or(""));
            prop_assert!(non_hex_sig.verify().is_err());
        }
    }

    #[test]
    fn prop_envelope_hex_encode_outputs_strictly_lowercase_id_and_signature(
        seed in any::<[u8; 32]>(),
        to in "[a-z0-9_-]{1,24}",
        audience in "[a-z0-9._-]{1,24}",
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let upper_from = lower_hex(&key.verifying_key().to_bytes()).to_ascii_uppercase();
        let env_res = Envelope::signed(
            &key,
            EnvelopeKind::FriendRequest,
            &upper_from,
            &to,
            &audience,
            None,
            at,
        );
        prop_assert!(env_res.is_ok());

        if let Ok(env) = env_res {
            prop_assert_eq!(env.id.len(), 32);
            prop_assert!(env.id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
            prop_assert_eq!(env.signature.len(), 128);
            prop_assert!(
                env.signature
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            );
            prop_assert!(env.verify().is_ok());

            let encoded = serde_json::to_vec(&env);
            prop_assert!(encoded.is_ok());
            if let Ok(bytes) = encoded {
                let decoded = serde_json::from_slice::<Envelope>(&bytes);
                prop_assert!(decoded.is_ok());
                if let Ok(roundtripped) = decoded {
                    prop_assert_eq!(roundtripped.id.as_str(), env.id.as_str());
                    prop_assert_eq!(roundtripped.signature.as_str(), env.signature.as_str());
                    prop_assert!(roundtripped.verify().is_ok());
                }
            }
        }
    }

    #[test]
    fn prop_envelope_uppercase_signature_decodes_to_same_bytes_and_verifies(
        seed in any::<[u8; 32]>(),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let from_hex = lower_hex(&key.verifying_key().to_bytes());
        let env_res = Envelope::signed(
            &key,
            EnvelopeKind::FriendRequest,
            &from_hex,
            "peer-z",
            "aud-z",
            None,
            at,
        );
        prop_assert!(env_res.is_ok());

        if let Ok(env) = env_res {
            let mut upper_sig = env.clone();
            upper_sig.signature = env.signature.to_ascii_uppercase();
            prop_assert!(upper_sig.verify().is_ok());

            let mut flipped = env;
            flipped.signature = flip_first_hex_nibble(&flipped.signature);
            prop_assert!(flipped.verify().is_err());
        }
    }
}
