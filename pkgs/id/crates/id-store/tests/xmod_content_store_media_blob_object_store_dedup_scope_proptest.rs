//! Cross-module property-based tests spanning `content_store`, `media`,
//! `blob_object_store`, and `dedup_scope` in `id-store` (`Refs #4405`).
//!
//! Validates end-to-end content addressing, media framing, retention pinning,
//! and deduplication-scope isolation invariants across the four modules:
//! - `MediaStream` credit/ceiling framing -> `MediaRef` verification & `ContentId` hash parity
//! - `MediaSort` metadata validation rules, `derived_refcount`, and `gc_eligible` boundaries
//! - `ContentStore` verified ingest, dedup, `read_range`, and fail-closed error classes
//! - `BlobObjectStore` retention pin validation, reachability roots, and redb reopen persistence
//! - `DedupIndex` / `dedup_key` cross-tenant/jurisdiction/scope isolation and refcount release
//! - Full 4-module pipeline consistency on identical BLAKE3 digests

use std::io::Cursor;

use futures_lite::StreamExt as _;
use id_core::graph::attribute::TenantId;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::residency::Jurisdiction;
use id_store::blob_object_store::{
    BLOB_STORE_SCHEMA_VERSION, BlobObjectStore, BlobObjectStoreError,
};
use id_store::content_id::raw_content_id;
use id_store::content_store::{ContentStore, ContentStoreConfig, ContentStoreError};
use id_store::dedup_scope::{
    Admitted, DedupError, DedupIndex, DedupScope, Released, ScopeSecret, SecretTable, StoreKind,
    dedup_key,
};
use id_store::media::{
    GC_GRACE_MS, MAX_MEDIA_BYTES, MediaError, MediaRecord, MediaRef, MediaSort, MediaStream,
    StreamEnd, StreamError, derived_refcount, gc_eligible,
};
use iroh_blobs::store::mem::MemStore;
use p2panda_core::Hash;
use proptest::prelude::*;
use tempfile::tempdir;

fn make_tenant(ch: char) -> Result<TenantId, String> {
    TenantId::parse(&ch.to_string().repeat(32)).map_err(|e| e.to_string())
}

fn arb_ascii_word(min_len: usize, max_len: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(b'a'..=b'z', min_len..=max_len)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_else(|_| "a".to_owned()))
}

fn arb_media_sort() -> impl Strategy<Value = MediaSort> {
    prop_oneof![
        Just(MediaSort::Image),
        Just(MediaSort::Audio),
        Just(MediaSort::Video),
    ]
}

fn valid_media_type_for(sort: MediaSort, sub: &str) -> String {
    format!("{}{sub}", sort.media_type_prefix())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `MediaStream` enforces credit windows and cumulative ceilings without corrupting
    /// `buffered_bytes()`, produces a `MediaRef` whose BLAKE3 hash matches both
    /// `iroh_blobs::Hash::new` and `raw_content_id`, and rejects post-end frames.
    #[test]
    fn prop_media_stream_to_media_ref_and_content_id_hash_parity(
        chunks in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..=32), 1..=6),
        sub in arb_ascii_word(1, 10),
        width in 1u32..=4096u32,
        height in 1u32..=4096u32,
        created_at in any::<u64>(),
        flip_idx in any::<usize>(),
    ) {
        let media_type = valid_media_type_for(MediaSort::Image, &sub);
        let assembled: Vec<u8> = chunks.iter().flat_map(|c| c.iter().copied()).collect();
        let total_len = u64::try_from(assembled.len()).unwrap_or(u64::MAX);

        // `with_ceiling` clamps only downward (never above MAX_MEDIA_BYTES).
        let mut stream = MediaStream::new(
            MediaSort::Image,
            &media_type,
            Some(width),
            Some(height),
            None,
            created_at,
            0,
        )
        .with_ceiling(MAX_MEDIA_BYTES.saturating_add(1024))
        .with_ceiling(total_len);
        prop_assert_eq!(stream.ceiling(), total_len);

        // Pushing with 0 credit returns Backpressure without buffering bytes.
        prop_assert_eq!(stream.push_frame(&chunks[0]), Err(StreamError::Backpressure));
        prop_assert!(stream.buffered_bytes().is_empty(), "assertion failed");

        for chunk in &chunks {
            stream.grant_credit(1);
            prop_assert!(stream.push_frame(chunk).is_ok(), "assertion failed");
            prop_assert_eq!(stream.credit(), 0);
        }
        prop_assert_eq!(stream.buffered_bytes(), assembled.as_slice());

        // Pushing 1 more byte exceeds the tightened ceiling without mutating buffered bytes.
        stream.grant_credit(1);
        let over_res = stream.push_frame(&[0xAB]);
        prop_assert!(matches!(
            over_res,
            Err(StreamError::Media(MediaError::Oversize { .. }))
        ), "assertion failed");
        prop_assert_eq!(stream.buffered_bytes(), assembled.as_slice());
        prop_assert_eq!(stream.credit(), 1);

        let finished = stream.finish_artifact();
        prop_assert!(finished.is_ok(), "assertion failed");
        let Ok(media_ref) = finished else {
            return Ok(());
        };
        prop_assert!(stream.is_terminated(), "assertion failed");
        prop_assert_eq!(stream.end(), Some(&StreamEnd::Artifact(media_ref.clone())));

        // Post-end frames and re-finishing fail with AlreadyEnded; disconnect is a no-op.
        prop_assert_eq!(stream.push_frame(&[]), Err(StreamError::AlreadyEnded));
        prop_assert_eq!(stream.finish_artifact(), Err(StreamError::AlreadyEnded));
        stream.disconnect();
        prop_assert_eq!(stream.end(), Some(&StreamEnd::Artifact(media_ref.clone())));

        // Verify content hash parity across MediaRef, iroh-blobs, and raw_content_id.
        prop_assert!(media_ref.verify_content(&assembled).is_ok(), "assertion failed");
        prop_assert_eq!(media_ref.blob_hash(), iroh_blobs::Hash::new(&assembled));
        let cid = raw_content_id(&assembled);
        prop_assert_eq!(media_ref.content.as_bytes(), cid.digest());

        // Altered length fails with MediaError::Size; altered bit fails with MediaError::Hash.
        let mut longer = assembled.clone();
        longer.push(0x01);
        prop_assert!(matches!(
            media_ref.verify_content(&longer),
            Err(MediaError::Size { .. })
        ), "assertion failed");
        if !assembled.is_empty() {
            let mut mutated = assembled.clone();
            let idx = flip_idx % mutated.len();
            mutated[idx] ^= 0x01;
            prop_assert_eq!(media_ref.verify_content(&mutated), Err(MediaError::Hash));
        }
    }

    /// `MediaRef::check`, `derived_refcount`, and `gc_eligible` enforce sort/metadata rules,
    /// oversize header rejection, derived live-reference counting, and saturating GC grace windows.
    #[test]
    fn prop_media_sort_metadata_rules_and_gc_grace_boundary(
        sort in arb_media_sort(),
        sub in arb_ascii_word(1, 10),
        payload in proptest::collection::vec(any::<u8>(), 0..=48),
        live_count in 0usize..=5usize,
        removed_count in 0usize..=5usize,
        zero_ref_since_ms in any::<u64>(),
    ) {
        let media_type = valid_media_type_for(sort, &sub);
        let (width, height, duration_ms) = match sort {
            MediaSort::Image => (Some(640), Some(480), None),
            MediaSort::Audio => (None, None, Some(1500)),
            MediaSort::Video => (Some(1280), Some(720), Some(3000)),
        };

        let media_res = MediaRef::for_bytes(
            sort,
            &media_type,
            &payload,
            width,
            height,
            duration_ms,
            1000,
        );
        prop_assert!(media_res.is_ok(), "assertion failed");
        let Ok(valid_ref) = media_res else {
            return Ok(());
        };

        // Oversize header is refused before any bytes move.
        let oversize = MediaRef {
            size: MAX_MEDIA_BYTES.saturating_add(1),
            ..valid_ref.clone()
        };
        prop_assert!(matches!(oversize.check(), Err(MediaError::Oversize { .. })), "assertion failed");

        // Half-given dimensions always fail with BadArgs.
        let half_dim = MediaRef {
            width: Some(100),
            height: None,
            ..valid_ref.clone()
        };
        prop_assert!(matches!(half_dim.check(), Err(MediaError::BadArgs(_))), "assertion failed");

        // Zero dimension always fails with BadArgs.
        let zero_dim = MediaRef {
            width: Some(0),
            height: Some(100),
            ..valid_ref.clone()
        };
        prop_assert!(matches!(zero_dim.check(), Err(MediaError::BadArgs(_))), "assertion failed");

        // Sort-specific constraints: Audio rejects dimensions, Image rejects duration.
        if sort == MediaSort::Audio {
            let audio_with_dims = MediaRef {
                width: Some(10),
                height: Some(10),
                ..valid_ref.clone()
            };
            prop_assert!(matches!(audio_with_dims.check(), Err(MediaError::BadArgs(_))), "assertion failed");
        }
        if sort == MediaSort::Image {
            let image_with_dur = MediaRef {
                duration_ms: Some(100),
                ..valid_ref.clone()
            };
            prop_assert!(matches!(image_with_dur.check(), Err(MediaError::BadArgs(_))), "assertion failed");
        }

        // derived_refcount counts only non-removed records matching content hash.
        let mut records: Vec<MediaRecord> = Vec::with_capacity(live_count + removed_count);
        for i in 0..live_count {
            let b = u8::try_from(i + 1).unwrap_or(1);
            records.push(MediaRecord {
                id: Hash::from_bytes([b; 32]),
                author: [b; 32],
                media: valid_ref.clone(),
                removal: None,
            });
        }
        for i in 0..removed_count {
            let b = u8::try_from(100 + i).unwrap_or(100);
            records.push(MediaRecord {
                id: Hash::from_bytes([b; 32]),
                author: [b; 32],
                media: valid_ref.clone(),
                removal: Some(Hash::from_bytes([b.wrapping_add(1); 32])),
            });
        }
        prop_assert_eq!(derived_refcount(&records, valid_ref.content), live_count);

        // GC grace period boundary uses saturating_add(GC_GRACE_MS).
        let eligible_at = zero_ref_since_ms.saturating_add(GC_GRACE_MS);
        prop_assert!(gc_eligible(zero_ref_since_ms, eligible_at), "assertion failed");
        if eligible_at > 0 {
            prop_assert!(!gc_eligible(zero_ref_since_ms, eligible_at - 1), "assertion failed");
        }
    }

    /// `ContentStore` ingests verified bytes, deduplicates repeats, serves exact `read_range`
    /// slices, and rejects truncated, overlong, oversize, and digest-mismatched uploads without
    /// committing anything.
    #[test]
    fn prop_content_store_ingest_dedup_range_and_error_rejection(
        payload in proptest::collection::vec(any::<u8>(), 0..=128),
        range_a in 0usize..=140usize,
        range_b in 0usize..=140usize,
    ) {
        let rt_res = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt_res.is_ok(), "assertion failed");
        let Ok(rt) = rt_res else {
            return Ok(());
        };

        let result: Result<(), TestCaseError> = rt.block_on(async {
            let mem = MemStore::new();
            let payload_len = u64::try_from(payload.len()).unwrap_or(u64::MAX);
            let cfg = ContentStoreConfig {
                max_object_bytes: payload_len.saturating_add(16),
                ..ContentStoreConfig::default()
            };
            let store = ContentStore::new(mem.blobs().clone(), cfg);

            let cid = raw_content_id(&payload);
            // The iroh-blobs MemStore already holds the empty blob, so the
            // empty payload starts present; every other payload starts absent.
            let initially_present = payload.is_empty();
            prop_assert_eq!(
                store.contains(&cid).await.ok(),
                Some(initially_present)
            );
            prop_assert_eq!(
                store.get(&cid).await.ok(),
                Some(initially_present.then(Vec::new))
            );

            // First ingest commits; newly_stored is false only for the
            // already-present empty blob (see Ingested::newly_stored).
            let first = store
                .ingest(&cid, payload_len, Cursor::new(payload.as_slice()))
                .await;
            prop_assert!(first.is_ok(), "assertion failed");
            if let Ok(ing) = first {
                prop_assert_eq!(ing.id, cid);
                prop_assert_eq!(ing.bytes, payload_len);
                prop_assert_eq!(ing.newly_stored, !initially_present);
            }

            // Second ingest deduplicates (newly_stored = false).
            let second = store
                .ingest(&cid, payload_len, Cursor::new(payload.as_slice()))
                .await;
            prop_assert!(second.is_ok(), "assertion failed");
            if let Ok(ing) = second {
                prop_assert!(!ing.newly_stored, "assertion failed");
            }
            prop_assert_eq!(store.contains(&cid).await.ok(), Some(true));
            prop_assert_eq!(store.get(&cid).await.ok(), Some(Some(payload.clone())));

            // read_range returns the exact byte slice [start, end) clamped to payload.len().
            let start = u64::try_from(range_a).unwrap_or(0);
            let end = u64::try_from(range_b).unwrap_or(0);
            let stream_res = store.read_range(&cid, start, end).await;
            prop_assert!(stream_res.is_ok(), "assertion failed");
            if let Ok(Some(mut stream)) = stream_res {
                let mut collected = Vec::new();
                while let Some(chunk_res) = stream.next().await {
                    prop_assert!(chunk_res.is_ok(), "assertion failed");
                    if let Ok(chunk) = chunk_res {
                        collected.extend_from_slice(&chunk);
                    }
                }
                let expected = if range_a >= range_b || range_a >= payload.len() {
                    Vec::new()
                } else {
                    payload[range_a..range_b.min(payload.len())].to_vec()
                };
                prop_assert_eq!(collected, expected);
            }

            // Truncated upload is refused and never committed.
            let mut alt = payload.clone();
            alt.push(0xFE);
            let alt_cid = raw_content_id(&alt);
            let trunc = store
                .ingest(&alt_cid, payload_len.saturating_add(2), Cursor::new(alt.as_slice()))
                .await;
            prop_assert!(matches!(trunc, Err(ContentStoreError::Truncated { .. })), "assertion failed");
            if let Err(err) = trunc {
                prop_assert_eq!(err.class(), "truncated");
            }
            prop_assert_eq!(store.contains(&alt_cid).await.ok(), Some(false));

            // Overlong upload is refused when declared_len < actual len.
            let overlong = store
                .ingest(&alt_cid, payload_len, Cursor::new(alt.as_slice()))
                .await;
            prop_assert!(matches!(overlong, Err(ContentStoreError::Overlong { .. })), "assertion failed");
            if let Err(err) = overlong {
                prop_assert_eq!(err.class(), "overlong");
            }

            // Exceeding max_object_bytes is refused with resource_limit.
            let too_big = store
                .ingest(
                    &alt_cid,
                    cfg.max_object_bytes.saturating_add(1),
                    Cursor::new(alt.as_slice()),
                )
                .await;
            if let Err(err) = too_big {
                prop_assert_eq!(err.class(), "resource_limit");
            } else {
                prop_assert!(false, "expected resource_limit rejection");
            }

            // Digest mismatch is refused with digest_mismatch.
            let wrong = store
                .ingest(&alt_cid, payload_len, Cursor::new(payload.as_slice()))
                .await;
            if let Err(err) = wrong {
                prop_assert_eq!(err.class(), "digest_mismatch");
            } else {
                prop_assert!(false, "expected digest_mismatch rejection");
            }
            Ok(())
        });
        result?;
    }

    /// `BlobObjectStore` validates retention pin reasons (rejecting blank, >256 bytes, and
    /// `migration:`-prefixed reasons), exposes pinned digests in `reachable_content_ids`, and
    /// persists pins across redb reopen.
    #[test]
    fn prop_blob_object_store_pin_reachability_and_reopen_roundtrip(
        payload in proptest::collection::vec(any::<u8>(), 0..=64),
        reason in arb_ascii_word(1, 32),
    ) {
        prop_assert_eq!(BLOB_STORE_SCHEMA_VERSION, 1);
        let dir_res = tempdir();
        prop_assert!(dir_res.is_ok(), "assertion failed");
        let Ok(dir) = dir_res else {
            return Ok(());
        };
        let db_path = dir.path().join("blobs.redb");

        let cid = raw_content_id(&payload);
        let expected_digest = *cid.digest();

        {
            let store_res = BlobObjectStore::open(&db_path);
            prop_assert!(store_res.is_ok(), "assertion failed");
            let Ok(store) = store_res else {
                return Ok(());
            };

            // Invalid pin reasons fail closed with InvalidPinReason.
            prop_assert!(matches!(
                store.pin_content(&cid, "   "),
                Err(BlobObjectStoreError::InvalidPinReason)
            ), "assertion failed");
            let reserved = format!("migration:{reason}");
            prop_assert!(matches!(
                store.pin_content(&cid, &reserved),
                Err(BlobObjectStoreError::InvalidPinReason)
            ), "assertion failed");
            let too_long = "r".repeat(257);
            prop_assert!(matches!(
                store.pin_content(&cid, &too_long),
                Err(BlobObjectStoreError::InvalidPinReason)
            ), "assertion failed");

            // Valid pin appears in reachable_content_ids.
            let pin_reason = format!("pin-{reason}");
            prop_assert!(store.pin_content(&cid, &pin_reason).is_ok(), "assertion failed");
            let roots = store.reachable_content_ids();
            prop_assert!(roots.is_ok(), "assertion failed");
            if let Ok(set) = roots {
                prop_assert!(set.contains(&expected_digest), "assertion failed");
            }
        }

        // Reopen preserves the pin; unpinning returns true then false and clears reachability.
        let reopened_res = BlobObjectStore::open(&db_path);
        prop_assert!(reopened_res.is_ok(), "assertion failed");
        let Ok(reopened) = reopened_res else {
            return Ok(());
        };
        let roots = reopened.reachable_content_ids();
        prop_assert!(roots.is_ok(), "assertion failed");
        if let Ok(set) = roots {
            prop_assert!(set.contains(&expected_digest), "assertion failed");
        }

        let pin_reason = format!("pin-{reason}");
        prop_assert_eq!(reopened.unpin_content(&cid, &pin_reason).ok(), Some(true));
        prop_assert_eq!(reopened.unpin_content(&cid, &pin_reason).ok(), Some(false));
        let roots_after = reopened.reachable_content_ids();
        prop_assert!(roots_after.is_ok(), "assertion failed");
        if let Ok(set) = roots_after {
            prop_assert!(!set.contains(&expected_digest), "assertion failed");
        }
    }

    /// `DedupIndex` and `dedup_key` isolate physical keys across `Local`, `Public`, tenants,
    /// jurisdictions, and rotated secrets; enforce fail-closed shared-bucket errors; and
    /// preserve per-scope refcount and release isolation.
    #[test]
    fn prop_dedup_scope_isolation_refcount_and_release_lifecycle(
        payload in proptest::collection::vec(any::<u8>(), 0..=64),
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        admit_count in 1usize..=5usize,
    ) {
        let Ok(tenant_a) = make_tenant('a') else {
            return Ok(());
        };
        let Ok(tenant_b) = make_tenant('b') else {
            return Ok(());
        };
        let eu = Jurisdiction("eu".to_owned());
        let us = Jurisdiction("us".to_owned());

        let mut secrets = SecretTable::default();
        secrets.insert(tenant_a.clone(), eu.clone(), ScopeSecret::new(secret_a));
        secrets.insert(tenant_a.clone(), us.clone(), ScopeSecret::new(secret_a));
        secrets.insert(tenant_b.clone(), eu.clone(), ScopeSecret::new(secret_b));

        // ScopeSecret Debug never prints raw bytes.
        prop_assert_eq!(format!("{:?}", ScopeSecret::new(secret_a)), "ScopeSecret(..)");

        let digest = *blake3::hash(&payload).as_bytes();
        let scope_a_eu = DedupScope::Tenant {
            tenant: tenant_a.clone(),
            jurisdiction: eu.clone(),
        };
        let scope_a_us = DedupScope::Tenant {
            tenant: tenant_a.clone(),
            jurisdiction: us.clone(),
        };
        let scope_b_eu = DedupScope::Tenant {
            tenant: tenant_b.clone(),
            jurisdiction: eu,
        };
        let scope_b_us = DedupScope::Tenant {
            tenant: tenant_b,
            jurisdiction: us,
        };

        // Fail-closed checks in SharedBucket.
        let mut shared = DedupIndex::new(StoreKind::SharedBucket);
        prop_assert_eq!(
            shared.admit(&DedupScope::Local, &digest, &secrets),
            Err(DedupError::LocalScopeInSharedBucket)
        );
        prop_assert_eq!(
            shared.admit(
                &DedupScope::Tenant {
                    tenant: tenant_a,
                    jurisdiction: Jurisdiction(String::new()),
                },
                &digest,
                &secrets,
            ),
            Err(DedupError::EmptyJurisdiction)
        );
        prop_assert_eq!(
            shared.admit(&scope_b_us, &digest, &secrets),
            Err(DedupError::MissingScopeSecret)
        );
        prop_assert_eq!(shared.objects(), 0);

        // Pairwise key separation across Local, Public, tenant A EU, tenant A US, tenant B EU.
        let k_local = dedup_key(&DedupScope::Local, &digest, &secrets);
        let k_public = dedup_key(&DedupScope::Public, &digest, &secrets);
        let k_a_eu = dedup_key(&scope_a_eu, &digest, &secrets);
        let k_a_us = dedup_key(&scope_a_us, &digest, &secrets);
        let k_b_eu = dedup_key(&scope_b_eu, &digest, &secrets);
        prop_assert!(k_local.is_ok() && k_public.is_ok() && k_a_eu.is_ok() && k_a_us.is_ok() && k_b_eu.is_ok(), "assertion failed");
        if let (Ok(kl), Ok(kp), Ok(kae), Ok(kau), Ok(kbe)) = (k_local, k_public, k_a_eu, k_a_us, k_b_eu) {
            let all = [kl, kp, kae, kau, kbe];
            for i in 0..all.len() {
                for j in (i + 1)..all.len() {
                    prop_assert_ne!(all[i], all[j]);
                }
            }
        }

        // Admit k times in scope_a_eu: Stored once, then Deduplicated k-1 times.
        let first = shared.admit(&scope_a_eu, &digest, &secrets);
        prop_assert!(matches!(first, Ok(Admitted::Stored(_))), "assertion failed");
        let Ok(Admitted::Stored(key_a)) = first else {
            return Ok(());
        };
        for _ in 1..admit_count {
            prop_assert_eq!(
                shared.admit(&scope_a_eu, &digest, &secrets),
                Ok(Admitted::Deduplicated(key_a))
            );
        }
        prop_assert_eq!(
            shared.references(&key_a),
            u64::try_from(admit_count).unwrap_or(u64::MAX)
        );

        // Releasing in another scope fails with UnknownObject and leaves scope_a_eu untouched.
        prop_assert_eq!(
            shared.release(&scope_b_eu, &digest, &secrets),
            Err(DedupError::UnknownObject)
        );
        prop_assert_eq!(
            shared.references(&key_a),
            u64::try_from(admit_count).unwrap_or(u64::MAX)
        );

        // Releasing admit_count times drains to LastReference and removes the object.
        for remaining in (1..admit_count).rev() {
            prop_assert_eq!(
                shared.release(&scope_a_eu, &digest, &secrets),
                Ok(Released::StillReferenced {
                    remaining: u64::try_from(remaining).unwrap_or(0),
                })
            );
        }
        prop_assert_eq!(
            shared.release(&scope_a_eu, &digest, &secrets),
            Ok(Released::LastReference { key: key_a })
        );
        prop_assert_eq!(shared.references(&key_a), 0);
        prop_assert_eq!(shared.objects(), 0);
    }

    /// End-to-end 4-module pipeline: bytes assembled in `MediaStream` -> `MediaRef` ->
    /// `ContentStore` ingest -> `BlobObjectStore` retention pin -> `DedupIndex` tenant/public
    /// admission & release all agree on the exact 32-byte BLAKE3 digest and isolate scopes.
    #[test]
    fn prop_cross_module_media_to_content_store_pin_and_dedup_scope_consistency(
        payload in proptest::collection::vec(any::<u8>(), 1..=96),
        secret_bytes in any::<[u8; 32]>(),
    ) {
        let rt_res = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt_res.is_ok(), "assertion failed");
        let Ok(rt) = rt_res else {
            return Ok(());
        };
        let dir_res = tempdir();
        prop_assert!(dir_res.is_ok(), "assertion failed");
        let Ok(dir) = dir_res else {
            return Ok(());
        };
        let Ok(tenant_a) = make_tenant('a') else {
            return Ok(());
        };

        let result: Result<(), TestCaseError> = rt.block_on(async {
            // 1. MediaStream -> MediaRef
            let mut stream = MediaStream::new(
                MediaSort::Audio,
                "audio/ogg",
                None,
                None,
                Some(2500),
                42,
                1,
            );
            prop_assert!(stream.push_frame(&payload).is_ok(), "assertion failed");
            let media_res = stream.finish_artifact();
            prop_assert!(media_res.is_ok(), "assertion failed");
            let Ok(media_ref) = media_res else {
                return Ok(());
            };

            // 2. ContentStore ingest under raw_content_id matching MediaRef digest
            let cid = ContentId::new(HashProfile::RawBlake3_256, *media_ref.content.as_bytes());
            prop_assert_eq!(cid, raw_content_id(&payload));
            prop_assert_eq!(
                media_ref.blob_hash(),
                iroh_blobs::Hash::from_bytes(*cid.digest())
            );

            let mem = MemStore::new();
            let content_store = ContentStore::new(mem.blobs().clone(), ContentStoreConfig::default());
            let ing = content_store
                .ingest(&cid, media_ref.size, Cursor::new(payload.as_slice()))
                .await;
            prop_assert!(ing.is_ok(), "assertion failed");
            prop_assert_eq!(content_store.get(&cid).await.ok(), Some(Some(payload.clone())));

            // 3. BlobObjectStore retention pin records the exact same digest as reachable
            let blob_store_res = BlobObjectStore::open(dir.path().join("pipeline.redb"));
            prop_assert!(blob_store_res.is_ok(), "assertion failed");
            let Ok(blob_store) = blob_store_res else {
                return Ok(());
            };
            prop_assert!(blob_store.pin_content(&cid, "media-pipeline").is_ok(), "assertion failed");
            let roots = blob_store.reachable_content_ids();
            prop_assert!(roots.is_ok(), "assertion failed");
            if let Ok(set) = roots {
                prop_assert!(set.contains(cid.digest()), "assertion failed");
            }

            // 4. DedupIndex admits in both Tenant and Public scopes independently; releasing Tenant
            // leaves Public intact and does not affect BlobObjectStore reachability.
            let mut secrets = SecretTable::default();
            let eu = Jurisdiction("eu".to_owned());
            secrets.insert(tenant_a.clone(), eu.clone(), ScopeSecret::new(secret_bytes));
            let tenant_scope = DedupScope::Tenant {
                tenant: tenant_a,
                jurisdiction: eu,
            };

            let mut dedup = DedupIndex::new(StoreKind::SharedBucket);
            let t_adm = dedup.admit(&tenant_scope, cid.digest(), &secrets);
            let p_adm = dedup.admit(&DedupScope::Public, cid.digest(), &secrets);
            prop_assert!(matches!(t_adm, Ok(Admitted::Stored(_))), "assertion failed");
            prop_assert!(matches!(p_adm, Ok(Admitted::Stored(_))), "assertion failed");
            if let (Ok(t), Ok(p)) = (t_adm, p_adm) {
                prop_assert_ne!(t.key(), p.key());
                prop_assert_eq!(
                    dedup.release(&tenant_scope, cid.digest(), &secrets),
                    Ok(Released::LastReference { key: t.key() })
                );
                prop_assert_eq!(dedup.references(&t.key()), 0);
                prop_assert_eq!(dedup.references(&p.key()), 1);
            }
            Ok(())
        });
        result?;
    }
}
