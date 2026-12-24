//! Cross-module property-based tests for `envelope` and `fileops`
//! (Run 45, `20261224-031243`, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::artifact::is_friend_request_id;
use id_sync::envelope::{Envelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN};
use id_sync::fileops::{
    FileOpError, FileOps, archive_tag_timestamp, is_blob_missing_message,
};
use iroh_blobs::Hash;
use proptest::prelude::*;

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn arb_envelope_kind() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept),
    ]
}

proptest! {
    #[test]
    fn envelope_sign_verify_sender_binding_and_tamper_detection(
        sender_seed in prop::array::uniform32(any::<u8>()),
        wrong_seed in prop::array::uniform32(any::<u8>()),
        recipient_seed in prop::array::uniform32(any::<u8>()),
        audience in "[a-z0-9_-]{3,24}",
        kind in arb_envelope_kind(),
        at in 0_u64..u64::MAX - 1,
    ) {
        prop_assume!(sender_seed != wrong_seed);
        prop_assert_eq!(FRIEND_ENVELOPE_DOMAIN, "id/friend-envelope");

        let sender_key = SigningKey::from_bytes(&sender_seed);
        let wrong_key = SigningKey::from_bytes(&wrong_seed);
        let from_hex = hex_lower(&sender_key.verifying_key().to_bytes());
        let to_hex = hex_lower(&SigningKey::from_bytes(&recipient_seed).verifying_key().to_bytes());

        // Signing with a mismatched key is refused at sign time (#8843).
        prop_assert!(
            Envelope::signed(&wrong_key, kind, &from_hex, &to_hex, &audience, None, at).is_err()
        );

        let env = Envelope::signed(&sender_key, kind, &from_hex, &to_hex, &audience, None, at).unwrap();
        prop_assert!(is_friend_request_id(&env.id));
        prop_assert!(env.verify().is_ok());

        // JSON round-trip preserves verification.
        let encoded = serde_json::to_vec(&env).unwrap();
        let decoded: Envelope = serde_json::from_slice(&encoded).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());

        // Mutating timestamp invalidates the signature.
        let mut tampered_at = env.clone();
        tampered_at.at = at + 1;
        prop_assert!(tampered_at.verify().is_err());

        // Mutating audience invalidates the signature.
        let mut tampered_aud = env;
        tampered_aud.audience.push('x');
        prop_assert!(tampered_aud.verify().is_err());
    }

    #[test]
    fn fileops_validate_name_accepts_safe_relative_and_rejects_unsafe_paths(
        seg1 in "[a-z][a-z0-9_-]{0,12}",
        seg2 in "[a-z][a-z0-9_-]{0,12}",
        ts in any::<u64>(),
    ) {
        let clean = format!("{seg1}/{seg2}.txt");
        prop_assert!(FileOps::validate_name(&clean).is_ok());

        // Whitespace-only -> EmptyName
        prop_assert!(matches!(FileOps::validate_name("   \t\n"), Err(FileOpError::EmptyName)));

        // Padded, rooted, traversal, and Windows drive prefix -> InvalidName
        prop_assert!(matches!(FileOps::validate_name(&format!(" {clean}")), Err(FileOpError::InvalidName(_))), "expected Err");
        prop_assert!(matches!(FileOps::validate_name(&format!("/{clean}")), Err(FileOpError::InvalidName(_))), "expected Err");
        prop_assert!(matches!(FileOps::validate_name(&format!("{seg1}/../{seg2}")), Err(FileOpError::InvalidName(_))), "expected Err");
        prop_assert!(matches!(FileOps::validate_name(&format!("{seg1}//{seg2}")), Err(FileOpError::InvalidName(_))), "expected Err");
        prop_assert!(matches!(FileOps::validate_name(&format!("C:{seg1}")), Err(FileOpError::InvalidName(_))), "expected Err");

        // Archive namespace -> ReservedArchiveName
        let archive = format!("{clean}.archive.{ts}");
        prop_assert!(matches!(FileOps::validate_name(&archive), Err(FileOpError::ReservedArchiveName(_))));
    }

    #[test]
    fn archive_tag_timestamp_parses_canonical_and_rejects_malformed(
        stem in "[a-z][a-z0-9._-]{0,16}",
        ts in any::<u64>(),
        bad_suffix in "[a-z]{1,8}",
    ) {
        let valid = format!("{{stem}}.archive.{{ts}}");
        prop_assert_eq!(archive_tag_timestamp(&valid), Some(ts));

        prop_assert_eq!(archive_tag_timestamp(&format!(".archive.{ts}")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!("{stem}.archive.")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!("{stem}.archive.{bad_suffix}")), None);
        prop_assert_eq!(
            archive_tag_timestamp(&format!("{stem}.archive.99999999999999999999999999")),
            None
        );
    }

    #[test]
    fn is_blob_missing_message_matches_blob_missing_display_only(
        hash_bytes in prop::array::uniform32(any::<u8>()),
        name in "[a-z]{1,12}",
    ) {
        let hash = Hash::from(hash_bytes);
        let blob_err = FileOpError::BlobMissing(hash).to_string();
        prop_assert!(is_blob_missing_message(&blob_err));

        prop_assert!(!is_blob_missing_message(&FileOpError::EmptyName.to_string()));
        prop_assert!(!is_blob_missing_message(&FileOpError::SameName.to_string()));
        prop_assert!(!is_blob_missing_message(&FileOpError::NotFound(name).to_string()));
    }
}
