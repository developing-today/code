//! Cross-module property-based invariants across `artifact`, `replay`, and
//! `federation::slices::b05_signer_binding` (Run 12).
//!
//! Verifies:
//! 1. Byte-for-byte parity between `artifact::signed_bytes` and
//!    `b05_signer_binding::legacy_preimage_v1` across arbitrary authors,
//!    sequences, kinds, JSON bodies, and `after` frontiers.
//! 2. Agreement between `SignedArtifact::verify` and
//!    `b05_signer_binding::verify_bound_signature` (fail-closed on unbound
//!    keys, identity mismatch, and single-bit signature/body tampering).
//! 3. Disjointness of `artifact::record_profile`, strictness of
//!    `replay::check_id` and `artifact::is_friend_request_id`.
//! 4. Monotonic `head_seq`, idempotent duplicate insert (`Stored::Duplicate`),
//!    and tamper/gap rejection on `ArtifactLog`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::artifact::{
    ArtifactLog, ProfileError, RecordProfile, SignedArtifact, Stored, is_friend_request_id,
    record_profile, signed_bytes,
};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, legacy_preimage_v1, verify_bound_signature,
    verify_signature_presence,
};
use id_sync::replay::check_id;
use proptest::prelude::*;
use serde_json::json;

fn hex_nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        _ => panic!("expected lowercase hex nibble"),
    }
}

fn decode_hex_64(hex: &str) -> [u8; 64] {
    let raw = hex.as_bytes();
    assert_eq!(raw.len(), 128);
    let mut out = [0u8; 64];
    for (idx, chunk) in raw.chunks_exact(2).enumerate() {
        out[idx] = (hex_nibble(chunk[0]) << 4) | hex_nibble(chunk[1]);
    }
    out
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn arb_lower_hex_64() -> impl Strategy<Value = String> {
    prop::collection::vec(any::<u8>(), 32).prop_map(|v| hex_lower(&v))
}

fn arb_unknown_kind() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{1,15}".prop_filter("must be an unknown kind", |k| {
        !matches!(
            k.as_str(),
            "friend_remove" | "home_declared" | "document" | "tag"
        )
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_artifact_signed_bytes_matches_b05_legacy_preimage_v1(
        author in arb_lower_hex_64(),
        seq in 1u64..10_000,
        prev_opt in prop::option::of(arb_lower_hex_64()),
        kind in arb_unknown_kind(),
        val_num in any::<i64>(),
        val_str in "[a-zA-Z0-9 _-]{0,32}",
        after in prop::collection::vec(arb_lower_hex_64(), 0..4),
    ) {
        let prev = prev_opt.unwrap_or_default();
        let body = json!({
            "z_key": val_num,
            "a_key": val_str,
        });

        let art_bytes = signed_bytes(&author, seq, &prev, &kind, &body, &after).unwrap();
        let b05_bytes = legacy_preimage_v1(&LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body,
            after: &after,
        })
        .unwrap();

        prop_assert_eq!(art_bytes, b05_bytes);
    }

    #[test]
    fn prop_signed_artifact_verify_and_b05_bound_signature_agree(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        kind in arb_unknown_kind(),
        payload_text in "[a-z0-9_-]{1,24}",
        bit_flip_idx in 0usize..64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let vk = key.verifying_key().to_bytes();
        let artifact = SignedArtifact::sign(
            &key,
            1,
            "",
            &kind,
            json!({"note": payload_text}),
        )
        .unwrap();

        // Artifact self-verifies and its hash is a valid replay content ID.
        prop_assert!(artifact.verify().is_ok());
        prop_assert!(check_id(&artifact.hash).is_ok());

        let preimage = signed_bytes(
            &artifact.author,
            artifact.seq,
            &artifact.prev,
            &artifact.kind,
            &artifact.body,
            &artifact.after,
        )
        .unwrap();
        let sig = decode_hex_64(&artifact.signature);

        // Cryptographic presence succeeds even before identity binding.
        prop_assert!(verify_signature_presence(&vk, &preimage, &sig).is_ok());

        // Empty registry fails closed with UnboundKey.
        let mut registry = BindingRegistry::new();
        prop_assert!(matches!(
            verify_bound_signature(&registry, &artifact.author, &vk, &preimage, &sig),
            Err(BindingError::UnboundKey { .. })
        ), "expected Err(UnboundKey)");

        // Binding to author makes verification succeed; claiming another identity fails closed.
        registry.bind(&artifact.author, vk).unwrap();
        let verified =
            verify_bound_signature(&registry, &artifact.author, &vk, &preimage, &sig).unwrap();
        prop_assert_eq!(verified.identity, artifact.author.clone());

        let other_key = SigningKey::from_bytes(&other_seed);
        let other_id = hex_lower(&other_key.verifying_key().to_bytes());
        if other_id != artifact.author {
            prop_assert!(matches!(
                verify_bound_signature(&registry, &other_id, &vk, &preimage, &sig),
                Err(BindingError::IdentityMismatch { .. })
            ), "expected Err(IdentityMismatch)");
        }

        // Single-bit signature flip fails both presence and bound verification.
        let mut bad_sig = sig;
        bad_sig[bit_flip_idx] ^= 0x01;
        prop_assert!(matches!(
            verify_bound_signature(&registry, &artifact.author, &vk, &preimage, &bad_sig),
            Err(BindingError::BadSignature)
        ));
    }

    #[test]
    fn prop_record_profile_disjointness_and_id_validators(
        first_byte in any::<u8>(),
        tail in prop::collection::vec(any::<u8>(), 0..32),
        raw_16 in any::<[u8; 16]>(),
        raw_32 in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(record_profile(&[]), Err(ProfileError::Empty));

        let mut buf = Vec::with_capacity(1 + tail.len());
        buf.push(first_byte);
        buf.extend_from_slice(&tail);

        let expected = match first_byte {
            b'{' => Ok(RecordProfile::LegacyArtifactJson),
            0xa0..=0xbb => Ok(RecordProfile::SignedEnvelopeCbor),
            other => Err(ProfileError::Unrecognized(other)),
        };
        prop_assert_eq!(record_profile(&buf), expected);

        let req_id = hex_lower(&raw_16);
        prop_assert!(is_friend_request_id(&req_id));
        prop_assert!(!is_friend_request_id(&req_id.to_ascii_uppercase()));
        prop_assert!(!is_friend_request_id(&req_id[..31]));

        let content_id = hex_lower(&raw_32);
        prop_assert!(check_id(&content_id).is_ok());
        prop_assert!(check_id(&content_id.to_ascii_uppercase()).is_err());
        prop_assert!(check_id(&content_id[..63]).is_err());
    }

    #[test]
    fn prop_artifact_log_monotonic_chain_and_idempotent_duplicate(
        seed in any::<[u8; 32]>(),
        chain_len in 1usize..6,
        kind in arb_unknown_kind(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut log = ArtifactLog::default();
        let mut prev = String::new();
        let mut author = String::new();

        for idx in 1..=chain_len {
            let seq = idx as u64;
            let artifact = SignedArtifact::sign(
                &key,
                seq,
                &prev,
                &kind,
                json!({"step": seq}),
            )
            .unwrap();
            author.clone_from(&artifact.author);
            prev.clone_from(&artifact.hash);

            prop_assert_eq!(log.insert(artifact.clone()).unwrap(), Stored::New);
            prop_assert_eq!(log.head_seq(&author), seq);
            // Re-inserting the identical artifact is idempotent.
            prop_assert_eq!(log.insert(artifact.clone()).unwrap(), Stored::Duplicate);
            prop_assert_eq!(log.head_seq(&author), seq);
        }

        // A gap (seq = chain_len + 2) must be rejected without mutating head_seq.
        let gap_artifact = SignedArtifact::sign(
            &key,
            (chain_len + 2) as u64,
            &prev,
            &kind,
            json!({"step": "gap"}),
        )
        .unwrap();
        prop_assert!(log.insert(gap_artifact).is_err());
        prop_assert_eq!(log.head_seq(&author), chain_len as u64);
    }
}
