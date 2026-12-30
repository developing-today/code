//! Cross-module property-based tests for `artifact`, `snapshot_serving`, and
//! `serving_limits`.
//!
//! Verifies `SignedArtifact` sign/verify/parse/JSON round-trips, `ArtifactLog`
//! insertion/idempotence/pagination, `record_profile` panic-freedom, and
//! `SnapshotServing` lossless pagination and owner-concurrency enforcement over
//! serialized signed-artifact snapshots.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::artifact::{ArtifactLog, Document, Kind, SignedArtifact, Stored, record_profile};
use id_sync::serving_limits::{OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

fn build_doc_chain(seed: [u8; 32], payloads: &[String]) -> Vec<SignedArtifact> {
    let key = SigningKey::from_bytes(&seed);
    let mut prev = String::new();
    let mut out = Vec::with_capacity(payloads.len());
    for (idx, text) in payloads.iter().enumerate() {
        let seq = u64::try_from(idx + 1).unwrap();
        let (kind_name, body) = Kind::Document(Document {
            media_type: "text/plain".to_string(),
            content: serde_json::Value::String(text.clone()),
        })
        .encode()
        .unwrap();
        let art = SignedArtifact::sign(&key, seq, &prev, kind_name, body).unwrap();
        prev = art.hash.clone();
        out.push(art);
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `SignedArtifact::sign` -> `verify` -> `parsed` -> `serde_json` round-trips
    /// losslessly, and `ArtifactLog::insert` preserves idempotence, monotonic `head_seq`,
    /// and `page` pagination.
    #[test]
    fn prop_artifact_sign_verify_log_and_json_roundtrip(
        seed in any::<[u8; 32]>(),
        texts in prop::collection::vec("[A-Za-z0-9 _-]{1,40}", 1..6),
    ) {
        let chain = build_doc_chain(seed, &texts);
        let author = chain[0].author.clone();
        let mut log = ArtifactLog::default();

        for (idx, art) in chain.iter().enumerate() {
            art.verify().unwrap();
            let parsed = art.parsed().unwrap();
            prop_assert!(matches!(parsed, Some(Kind::Document(_))));

            // JSON round-trip preserves exact struct & verification.
            let json = serde_json::to_string(art).unwrap();
            let decoded: SignedArtifact = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(&decoded, art);
            decoded.verify().unwrap();

            // First insert is New; second insert of identical artifact is Duplicate.
            prop_assert_eq!(log.insert(decoded.clone()).unwrap(), Stored::New);
            prop_assert_eq!(log.insert(decoded).unwrap(), Stored::Duplicate);
            prop_assert_eq!(log.head_seq(&author), u64::try_from(idx + 1).unwrap());
        }

        // Full page from 0 returns the complete chain in seq order.
        let paged = log.page(&author, 0);
        prop_assert_eq!(paged.len(), chain.len());
        prop_assert_eq!(paged, chain);
    }

    /// `record_profile` is total and panic-free over arbitrary byte slices.
    #[test]
    fn prop_artifact_record_profile_panic_free(
        raw in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let _ = record_profile(&raw);
    }

    /// `SnapshotServing::serve_page` paginates serialized `SignedArtifact` snapshots
    /// losslessly using `resume_from`, delivering every artifact exactly once in
    /// snapshot order, and returns an empty complete page when `from` is past the end.
    #[test]
    fn prop_snapshot_serving_paginates_signed_artifacts_losslessly(
        seed in any::<[u8; 32]>(),
        texts in prop::collection::vec("[A-Za-z0-9]{1,32}", 1..10),
        max_objects in 1u64..4,
    ) {
        let chain = build_doc_chain(seed, &texts);
        let serialized: Vec<Vec<u8>> = chain
            .iter()
            .map(|a| serde_json::to_vec(a).unwrap())
            .collect();

        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1_000,
            max_bytes_per_window: 10 * 1024 * 1024,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: 1024 * 1024,
            max_requests_per_minute: 100,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);

        let mut collected: Vec<Vec<u8>> = Vec::new();
        let mut from = 0u64;
        let mut now_ms = 1_000u64;

        loop {
            let ctx = SnapshotReadContext {
                owner: "owner-1",
                share: "share-1",
                reader: "reader-1",
                owner_tuned_limits: None,
                now_ms,
            };
            let page = serving.serve_page(&ctx, &serialized, from).unwrap();
            prop_assert!(u64::try_from(page.objects.len()).unwrap() <= max_objects);
            for obj in page.objects {
                collected.push(obj.clone());
            }
            match page.fetch.resume_from {
                Some(next) => {
                    prop_assert!(next > from);
                    from = next;
                    now_ms += 1;
                }
                None => break,
            }
        }

        prop_assert_eq!(collected.len(), serialized.len());
        prop_assert_eq!(collected, serialized.clone());

        // Resuming past the end of the snapshot returns an empty complete page without panicking.
        let past_end_ctx = SnapshotReadContext {
            owner: "owner-1",
            share: "share-1",
            reader: "reader-1",
            owner_tuned_limits: None,
            now_ms: now_ms + 1,
        };
        let empty = serving
            .serve_page(&past_end_ctx, &serialized, u64::try_from(serialized.len() + 5).unwrap())
            .unwrap();
        prop_assert!(empty.objects.is_empty());
        prop_assert_eq!(empty.fetch.resume_from, None);
    }

    /// `SnapshotServing` enforces `max_concurrent_fetches` per owner and releases slots
    /// cleanly on `end_owner_fetch`.
    #[test]
    fn prop_snapshot_serving_enforces_owner_concurrency_ceiling(
        max_conc in 1u32..6,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 100,
            max_bytes_per_window: 1024 * 1024,
            window_ms: 60_000,
            max_concurrent_fetches: max_conc,
        };
        let mut serving = SnapshotServing::new(owner_limits, ShareServingLimits::v1_defaults());

        for _ in 0..max_conc {
            serving.begin_owner_fetch("owner-x").unwrap();
        }
        prop_assert!(matches!(
            serving.begin_owner_fetch("owner-x"),
            Err(ServingRefusal::OwnerConcurrencyExceeded { .. })
        ), "expected OwnerConcurrencyExceeded");
        // Unrelated owner is unaffected.
        serving.begin_owner_fetch("owner-y").unwrap();
        serving.end_owner_fetch("owner-y");

        // Releasing one slot allows a new fetch for owner-x.
        serving.end_owner_fetch("owner-x");
        serving.begin_owner_fetch("owner-x").unwrap();
    }
}
