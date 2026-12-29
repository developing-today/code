//! Property-based tests for `id_sync::announcement` and `id_sync::federation::record_join`.
//!
//! Audited modules:
//! - `pkgs/id/crates/id-sync/src/announcement.rs`
//! - `pkgs/id/crates/id-sync/src/federation/record_join.rs`
//!
//! Refs #4406.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_TAGS, Occupancy, SignedAnnouncement,
    Subject, Visibility,
};
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

fn sample_announcement(
    key: &SigningKey,
    name: String,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
    use_program: bool,
    facts_hash: Option<[u8; 32]>,
) -> Announcement {
    let world_id = key.verifying_key().to_bytes();
    let subject = if use_program {
        Subject::Program {
            content_hash: [0xAB_u8; 32],
        }
    } else {
        Subject::Endpoint {
            node_id: world_id,
            relay: Some("https://relay.example.com".to_owned()),
        }
    };
    Announcement {
        world_id,
        name,
        description: "world description".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["rust".to_owned(), "sync".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash,
    }
}

proptest! {
    #[test]
    fn signed_announcement_cbor_round_trip_and_time_window(
        key_bytes in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9 _-]{1,32}",
        issued_at in 1_000_u64..1_000_000_000_u64,
        lifetime in 1_u64..=MAX_LIFETIME_SECONDS,
        seq in 1_u64..100_000_u64,
        use_program in any::<bool>(),
        facts in prop::option::of(any::<[u8; 32]>()),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let ann = sample_announcement(&key, name, issued_at, lifetime, seq, use_program, facts);
        let signed = SignedAnnouncement::sign(&key, ann.clone())
            .map_err(failed("valid announcement should sign cleanly"))?;

        let bytes = signed.to_bytes().map_err(failed("signed announcement should encode as CBOR"))?;
        let decoded = SignedAnnouncement::from_bytes(&bytes)
            .map_err(failed("CBOR bytes should decode back to SignedAnnouncement"))?;
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());
        prop_assert!(decoded.verify_at(issued_at).is_ok());
        // The validity window is half-open: the announcement is
        // expired AT expires_at.
        prop_assert!(decoded.verify_at(ann.expires_at - 1).is_ok());
        prop_assert!(decoded.verify_at(ann.expires_at).is_err());
        prop_assert!(decoded.verify_at(ann.expires_at.saturating_add(1)).is_err());
    }

    #[test]
    fn announcement_accepts_after_enforces_strict_seq_monotonicity(
        key_bytes in any::<[u8; 32]>(),
        seq_a in 1_u64..100_000_u64,
        seq_b in 1_u64..100_000_u64,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let prev = sample_announcement(&key, "alpha".to_owned(), 10_000, 3600, seq_a, false, None);
        let next = sample_announcement(&key, "alpha".to_owned(), 10_000, 3600, seq_b, false, None);
        prop_assert_eq!(next.accepts_after(Some(&prev)).is_ok(), seq_b > seq_a);
        prop_assert!(next.accepts_after(None).is_ok());
    }

    #[test]
    fn announcement_rejects_excessive_lifetime_name_and_tags(
        key_bytes in any::<[u8; 32]>(),
        over_life in 1_u64..100_000_u64,
        extra_chars in 1_usize..32_usize,
        extra_tags in 1_usize..6_usize,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let mut too_long_life =
            sample_announcement(&key, "ok".to_owned(), 1_000, MAX_LIFETIME_SECONDS, 1, false, None);
        too_long_life.expires_at = too_long_life.expires_at.saturating_add(over_life);
        prop_assert!(too_long_life.validate().is_err());

        let long_name = "a".repeat(MAX_NAME_CHARS.saturating_add(extra_chars));
        let bad_name = sample_announcement(&key, long_name, 1_000, 60, 1, false, None);
        prop_assert!(bad_name.validate().is_err());

        let mut too_many_tags = sample_announcement(&key, "ok".to_owned(), 1_000, 60, 1, false, None);
        too_many_tags.tags = (0..MAX_TAGS.saturating_add(extra_tags))
            .map(|i| format!("t{i}"))
            .collect();
        prop_assert!(too_many_tags.validate().is_err());
    }

    #[test]
    fn record_join_rejects_mismatched_event_id_and_non_envelope_bodies(
        body in prop::collection::vec(any::<u8>(), 0..96),
        verifying_key in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        flip_byte in 0_usize..32_usize,
    ) {
        let digest = *blake3::hash(&body).as_bytes();
        prop_assert!(is_joined_record(&digest, &body));

        let mut wrong_id = digest;
        wrong_id[flip_byte] ^= 0xFF;
        prop_assert_eq!(
            check_join(&wrong_id, &verifying_key, &object_id, &body),
            Err(JoinRefusal::EventIdMismatch)
        );

        // Random bytes with matching BLAKE3 digest fail as BodyNotEnvelope unless they
        // happen to decode as a valid envelope (vanishingly unlikely for arbitrary bytes).
        let res = check_join(&digest, &verifying_key, &object_id, &body);
        prop_assert!(matches!(
            res,
            Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
        ), "expected Err(JoinRefusal::BodyNotEnvelope)");
    }
}
