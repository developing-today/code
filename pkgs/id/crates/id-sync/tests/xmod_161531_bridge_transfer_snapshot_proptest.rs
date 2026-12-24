//! Cross-module property-based tests for `bridge`, `transfer`, and `snapshot_serving`.
//!
//! Run 36 (`20261223-161531`) — producer-complete, statically audited.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::bridge::{
    BridgeDialer, BridgeLimits, Head, auth_transcript, body_hash_hex, decode_batch, encode_batch,
};
use id_sync::serving_limits::{OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use id_sync::transfer::TransferReceipt;
use iroh_base::EndpointId;
use iroh_blobs::Hash;
use proptest::prelude::*;

proptest! {
    #[test]
    fn bridge_batch_roundtrip_and_limits_enforced(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..96), 0..16),
        max_event_bytes in 1usize..128,
        max_batch_events in 1usize..20,
        max_batch_bytes in 16usize..2048,
    ) {
        let encoded = encode_batch(&events);
        let generous = BridgeLimits::default();
        let decoded = decode_batch(&encoded, &generous).expect("default limits accept small batch");
        prop_assert_eq!(&decoded, &events);

        let tight = BridgeLimits {
            max_event_bytes,
            max_batch_events,
            max_batch_bytes,
            max_want_ids: 512,
        };
        let exceeds_count = events.len() > max_batch_events;
        let exceeds_event = events.iter().any(|ev| ev.len() > max_event_bytes);
        let exceeds_total = encoded.len() > max_batch_bytes;

        let res = decode_batch(&encoded, &tight);
        if exceeds_count || exceeds_event || exceeds_total {
            prop_assert!(res.is_err(), "expected decode_batch to reject over-limit batch");
        } else {
            prop_assert_eq!(res.expect("within tight limits"), events);
        }
    }

    #[test]
    fn bridge_auth_transcript_body_hash_and_head_serde(
        binding_id in "[a-z0-9_-]{1,24}",
        nonce_hex in "[0-9a-f]{16,32}",
        context in "[a-z0-9._-]{1,24}",
        body in prop::collection::vec(any::<u8>(), 0..128),
        author in "[0-9a-f]{64}",
        next_seq in any::<u64>(),
        head_opt in prop::option::of("[0-9a-f]{64}"),
    ) {
        let h1 = body_hash_hex(&body);
        let h2 = body_hash_hex(&body);
        prop_assert_eq!(&h1, &h2);
        prop_assert_eq!(h1.len(), 64);
        prop_assert!(h1.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        let mut mutated = body.clone();
        mutated.push(0xA5);
        let mutated_hash = body_hash_hex(&mutated);
        prop_assert_ne!(h1.as_str(), mutated_hash.as_str());

        let t1 = auth_transcript(&binding_id, &nonce_hex, &context, &h1);
        let t2 = auth_transcript(&binding_id, &nonce_hex, &context, &h1);
        prop_assert_eq!(&t1, &t2);
        let alt_ctx = format!("{context}-alt");
        prop_assert_ne!(t1, auth_transcript(&binding_id, &nonce_hex, &alt_ctx, &h1));

        let head = Head {
            author,
            next_seq,
            head: head_opt,
        };
        let json = serde_json::to_vec(&head).expect("serialize Head");
        let parsed: Head = serde_json::from_slice(&json).expect("deserialize Head");
        prop_assert_eq!(parsed, head);
    }

    #[test]
    fn snapshot_serving_page_resume_reconstructs_exact_cut(
        snapshot in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..48), 0..24),
        max_objects in 1u64..8,
        max_bytes in 1u64..128,
        tuned_objects in 1u64..12,
        tuned_bytes in 1u64..256,
        now_ms in 1_000u64..100_000,
    ) {
        let platform = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 128,
        };
        let tuned = ShareServingLimits {
            max_objects_per_fetch: tuned_objects,
            max_bytes_per_fetch: tuned_bytes,
            max_requests_per_minute: 256,
        };
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 1_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let mut serving = SnapshotServing::new(owner_limits, platform);
        let ctx = SnapshotReadContext {
            owner: "owner-a",
            share: "share-1",
            reader: "reader-1",
            owner_tuned_limits: Some(&tuned),
            now_ms,
        };

        let mut collected: Vec<Vec<u8>> = Vec::new();
        let mut cursor = 0u64;
        for _ in 0..=snapshot.len() + 2 {
            let page = serving
                .serve_page(&ctx, &snapshot, cursor)
                .expect("generous rate/aggregate limits allow paging");
            prop_assert_eq!(page.fetch.capped_by.is_some(), page.fetch.resume_from.is_some());
            prop_assert_eq!(page.objects.len() as u64, page.fetch.objects);
            for obj in page.objects {
                collected.push(obj.clone());
            }
            match page.fetch.resume_from {
                Some(next) => {
                    prop_assert!(next > cursor, "resume cursor must advance strictly");
                    cursor = next;
                }
                None => break,
            }
        }
        prop_assert_eq!(&collected, &snapshot);

        // Out-of-range resume returns an empty complete page without panicking.
        let past_end = (snapshot.len() as u64).saturating_add(5);
        let empty = serving
            .serve_page(&ctx, &snapshot, past_end)
            .expect("out-of-range resume succeeds");
        prop_assert!(empty.objects.is_empty());
        prop_assert!(empty.fetch.capped_by.is_none());
        prop_assert!(empty.fetch.resume_from.is_none());
    }

    #[test]
    fn snapshot_serving_enforces_concurrency_rate_and_aggregate_caps(
        max_rpm in 1u32..4,
        max_concurrent in 1u32..4,
        window_ms in 10_000u64..120_000,
        now_ms in 10_000u64..50_000,
    ) {
        let platform = ShareServingLimits {
            max_objects_per_fetch: 4,
            max_bytes_per_fetch: 64,
            max_requests_per_minute: max_rpm,
        };
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: u64::from(max_rpm) * 4,
            max_bytes_per_window: 1024,
            window_ms,
            max_concurrent_fetches: max_concurrent,
        };
        let mut serving = SnapshotServing::new(owner_limits, platform);

        // Fill concurrency slots.
        for _ in 0..max_concurrent {
            prop_assert!(serving.begin_owner_fetch("owner-x").is_ok());
        }
        prop_assert_eq!(
            serving.begin_owner_fetch("owner-x"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        for _ in 0..max_concurrent {
            serving.end_owner_fetch("owner-x");
        }

        // Exhaust per-(share, reader) rate cap.
        let snap = vec![vec![1u8; 8]];
        let ctx = SnapshotReadContext {
            owner: "owner-x",
            share: "share-x",
            reader: "reader-x",
            owner_tuned_limits: None,
            now_ms,
        };
        for _ in 0..max_rpm {
            prop_assert!(serving.serve_page(&ctx, &snap, 0).is_ok());
        }
        let refused = serving.serve_page(&ctx, &snap, 0);
        prop_assert!(matches!(refused, Err(ServingRefusal::RateLimited { .. })), "expected RateLimited");

        // Advancing past both the 1-minute rate window and aggregate window restores access.
        let later = now_ms.saturating_add(window_ms.max(60_000)).saturating_add(1);
        serving.prune(later);
        let ctx_later = SnapshotReadContext { now_ms: later, ..ctx };
        prop_assert!(serving.serve_page(&ctx_later, &snap, 0).is_ok());
    }

    #[test]
    fn transfer_receipt_and_bridge_dialer_token_invariants(
        seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..64),
        source_name in "[a-z0-9._-]{1,24}",
        dest_name in "[a-z0-9._-]{1,24}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
        token in prop::option::of("[a-zA-Z0-9_-]{4,32}"),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let dest = EndpointId::from_bytes(&key.verifying_key().to_bytes())
            .expect("valid ed25519 public key");
        let hash = Hash::new(&payload);
        let receipt = TransferReceipt {
            hash,
            source_name,
            dest_name,
            dest,
            already_present,
            replaced,
        };
        prop_assert_eq!(&receipt.clone(), &receipt);

        let mut dialer = BridgeDialer::new("binding-xmod", key);
        prop_assert!(dialer.resume_token().is_none());
        dialer.set_resume_token(token.clone());
        prop_assert_eq!(dialer.resume_token(), token.as_deref());
    }
}
