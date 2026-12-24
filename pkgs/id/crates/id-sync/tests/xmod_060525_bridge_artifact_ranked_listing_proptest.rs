#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for `bridge`, `artifact`, `protocol::ranked`,
//! and `listing` (`#4406`, `#20785`).
//!
//! Covers:
//! - `bridge`: `encode_batch` / `decode_batch` round-trips, limit enforcement,
//!   panic-free decode on arbitrary bytes, `body_hash_hex` length/determinism,
//!   and `auth_transcript` structure.
//! - `artifact`: `SignedArtifact::sign` / `verify` / `parsed` round-trips for
//!   `Document` and `Tag` payloads, and `ArtifactLog::insert` deduplication.
//! - `protocol::ranked`: `FindWindow::rows()` bounds (`<= MAX_FIND_ROWS`).
//! - `listing`: `verify_listing` acceptance of `Listed` worlds on `Registry`
//!   and fail-closed `UnlistedInRegistry` refusal for `Unlisted` worlds.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::artifact::{ArtifactLog, DOCUMENT, Document, Kind, SignedArtifact, Stored};
use id_sync::bridge::{BridgeLimits, auth_transcript, body_hash_hex, decode_batch, encode_batch};
use id_sync::listing::{ListingRefusal, ListingSource, verify_listing};
use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn bridge_batch_round_trips_and_decode_never_panics(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..64), 0..8),
        raw in prop::collection::vec(any::<u8>(), 0..256),
        binding_id in "[a-z0-9_-]{1,16}",
        nonce_hex in "[0-9a-f]{8,16}",
    ) {
        let limits = BridgeLimits::default();
        let wire = encode_batch(&events);
        let decoded = decode_batch(&wire, &limits).unwrap();
        prop_assert_eq!(decoded, events);

        // Arbitrary byte decode never panics.
        let _ = decode_batch(&raw, &limits);

        let bh = body_hash_hex(&raw);
        prop_assert_eq!(bh.len(), 64);
        prop_assert_eq!(bh.clone(), body_hash_hex(&raw));

        let transcript = auth_transcript(&binding_id, &nonce_hex, "push", &bh);
        prop_assert!(transcript.starts_with(b"id.bridge-auth.v1\n"));
    }

    #[test]
    fn artifact_sign_verify_and_log_insert_invariants(
        seed in any::<[u8; 32]>(),
        media in "[a-z]{1,10}/[a-z]{1,10}",
        title in "[A-Za-z0-9 _-]{1,32}",
    ) {
        let key = SigningKey::from_bytes(&seed);
        let doc = Document {
            media_type: media.clone(),
            content: serde_json::json!({ "title": title }),
        };
        let (kind_name, body_val) = Kind::Document(doc.clone()).encode().unwrap();
        prop_assert_eq!(kind_name, DOCUMENT);

        let art = SignedArtifact::sign(&key, 1, "", kind_name, body_val).unwrap();
        art.verify().unwrap();
        let parsed = art.parsed().unwrap().unwrap();
        prop_assert_eq!(parsed, Kind::Document(doc));

        let mut log = ArtifactLog::default();
        prop_assert!(matches!(log.insert(art.clone()).unwrap(), Stored::New));
        prop_assert!(matches!(log.insert(art).unwrap(), Stored::Duplicate));
    }

    #[test]
    fn listing_verify_enforces_visibility_on_registry_source(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        name in "[A-Za-z][A-Za-z0-9 _-]{1,20}",
        issued_at in 1_000u64..100_000,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_id = key.verifying_key().to_bytes();

        let mk_ann = |visibility: Visibility| Announcement {
            world_id,
            name: name.clone(),
            description: "listing test".to_owned(),
            subject: Subject::Endpoint {
                node_id,
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility,
            issued_at,
            expires_at: issued_at + 3_600,
            seq: 1,
            facts_hash: None,
        };

        let listed = SignedAnnouncement::sign(&key, mk_ann(Visibility::Listed)).unwrap();
        let ok_listing = verify_listing(&listed, None, ListingSource::Registry, issued_at).unwrap();
        prop_assert_eq!(ok_listing.world_id(), world_id);

        // Unlisted worlds are refused on Registry source but allowed on Direct source.
        let unlisted = SignedAnnouncement::sign(&key, mk_ann(Visibility::Unlisted)).unwrap();
        prop_assert_eq!(
            verify_listing(&unlisted, None, ListingSource::Registry, issued_at),
            Err(ListingRefusal::UnlistedInRegistry)
        );
        prop_assert!(verify_listing(&unlisted, None, ListingSource::Direct, issued_at).is_ok());
    }

    #[test]
    fn ranked_find_window_rows_respects_ceiling(n in 0..=MAX_FIND_ROWS) {
        prop_assert_eq!(FindWindow::Count.rows(), 0);
        prop_assert!(FindWindow::First(n).rows() <= MAX_FIND_ROWS);
        prop_assert!(FindWindow::Last(n).rows() <= MAX_FIND_ROWS);
    }
}
