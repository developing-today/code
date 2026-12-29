#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based integration tests for `artifact`, `log_sync`,
//! and `negative_cache` in `id-sync`.
//!
//! Covers `SignedArtifact` sign/verify/tamper rejection, `ArtifactLog`
//! deduplication and monotonic paging, `record_profile` classification,
//! `log_sync` protocol constants and `Tally`/`Initiator` defaults, and
//! `NegativeResolutionCache` TTL saturation, pruning, and budget conservation.

use ed25519_dalek::SigningKey;
use id_sync::artifact::{
    ArtifactLog, Document, Kind, ProfileError, RecordProfile, Stored, Tag, is_friend_request_id,
    record_profile,
};
use id_sync::log_sync::{Initiator, SYNC_ALPN, SYNC_ALPN_V2, Tally};
use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_artifact_log_sign_dedup_paging_and_tamper_rejection(
        seed in any::<[u8; 32]>(),
        docs in prop::collection::vec("[a-zA-Z0-9 _-]{1,32}", 1..6),
        tag_name in "[a-z0-9_-]{1,16}",
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let mut log = ArtifactLog::default();
        let mut author = String::new();

        for (idx, text) in docs.iter().enumerate() {
            let kind = Kind::Document(Document {
                media_type: "text/plain".to_owned(),
                content: serde_json::json!({ "text": text, "idx": idx }),
            });
            let art = log.sign(&sk, &kind).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
            author = art.author.clone();
            prop_assert!(art.verify().is_ok());

            // First insert stores; second identical insert reports Duplicate.
            prop_assert_eq!(log.insert(art.clone()).map_err(|e| TestCaseError::fail(format!("{e:?}")))?, Stored::New);
            prop_assert_eq!(log.insert(art.clone()).map_err(|e| TestCaseError::fail(format!("{e:?}")))?, Stored::Duplicate);

            // Tampering with body must fail signature verification.
            let mut tampered = art;
            tampered.body = serde_json::json!({ "tampered": true });
            prop_assert!(tampered.verify().is_err());
        }

        // Also sign a Tag artifact to confirm mixed kinds preserve head_seq.
        let tag_kind = Kind::Tag(Tag {
            subject: author.clone(),
            name: tag_name,
            value: Some("ok".to_owned()),
        });
        let tag_art = log.sign(&sk, &tag_kind).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(log.insert(tag_art).map_err(|e| TestCaseError::fail(format!("{e:?}")))?, Stored::New);

        let expected_head = (docs.len() + 1) as u64;
        prop_assert_eq!(log.head_seq(&author), expected_head);

        let page_all = log.page(&author, 0);
        prop_assert_eq!(page_all.len(), docs.len() + 1);
        for (i, item) in page_all.iter().enumerate() {
            prop_assert_eq!(item.seq, (i + 1) as u64);
        }
        prop_assert!(log.page(&author, expected_head).is_empty());
    }

    #[test]
    fn prop_record_profile_and_friend_request_id_boundaries(
        cbor_tag in 0xa0_u8..=0xbb_u8,
        tail in prop::collection::vec(any::<u8>(), 0..24),
        raw_id in any::<[u8; 16]>(),
    ) {
        prop_assert_eq!(record_profile(&[]), Err(ProfileError::Empty));
        let mut json_buf = vec![b'{'];
        json_buf.extend_from_slice(&tail);
        prop_assert_eq!(record_profile(&json_buf), Ok(RecordProfile::LegacyArtifactJson));

        let mut cbor_buf = vec![cbor_tag];
        cbor_buf.extend_from_slice(&tail);
        prop_assert_eq!(record_profile(&cbor_buf), Ok(RecordProfile::SignedEnvelopeCbor));

        let mut hex = String::with_capacity(32);
        for b in raw_id {
            use std::fmt::Write as _;
            let _ = write!(hex, "{b:02x}");
        }
        prop_assert!(is_friend_request_id(&hex));
        prop_assert!(!is_friend_request_id(&hex[..31]));

        // Verify log_sync ALPNs and default Tally/Initiator invariants.
        prop_assert_ne!(SYNC_ALPN, SYNC_ALPN_V2);
        let tally = Tally::default();
        prop_assert_eq!(tally.accepted, 0);
        prop_assert_eq!(tally.duplicates, 0);
        let _init = Initiator::new();
    }

    #[test]
    fn prop_negative_cache_ttl_saturation_pruning_and_budget_conservation(
        keys in prop::collection::vec(any::<[u8; 32]>(), 1..20),
        now in 0_u64..10_000_u64,
        ttl in 1_u64..5_000_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        prop_assert!(cache.is_empty());

        // Zero-TTL insertion never retains an entry.
        cache.insert(keys[0], now, 0);
        prop_assert!(cache.is_empty());
        prop_assert!(!cache.contains(&keys[0], now));

        // Insert all keys with non-zero TTL.
        for &k in &keys {
            cache.insert(k, now, ttl);
        }
        prop_assert_eq!(
            cache.payload_bytes() + cache.remaining_budget_bytes(),
            cache.budget_bytes()
        );
        prop_assert!(cache.contains(&keys[0], now));

        // At now + ttl, all entries expire and prune_expired removes all of them.
        let expiry = now.saturating_add(ttl);
        let count_before = cache.entry_count();
        let removed = cache.prune_expired(expiry);
        prop_assert_eq!(removed, count_before);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);

        // Saturating u64::MAX TTL stays live at u64::MAX - 1.
        cache.insert(keys[0], u64::MAX - 5, u64::MAX);
        prop_assert!(cache.contains(&keys[0], u64::MAX - 1));
    }
}
