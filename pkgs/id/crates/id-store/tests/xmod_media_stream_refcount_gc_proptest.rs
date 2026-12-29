//! Cross-module property-based integration tests for `media`, `stream_subscribe`,
//! `use_count_bounds`, and `gc`.
//!
//! Validates:
//! - [`MediaStream`] arbitrary frame chunking, credit window accounting, and
//!   artifact assembly equivalence with [`MediaRef::for_bytes`].
//! - [`derived_refcount`] accuracy under mixed live/removed [`MediaRecord`] sets
//!   and [`gc_eligible`] grace-period saturation boundaries.
//! - [`HostUseEnforcer`] admission bounds, `would_admit` parity, and unlimited
//!   policy behavior across [`CapabilityGrant`]s.
//! - [`StreamCursor`] canonical CBOR encode/decode round-trips.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use id_core::id_shape::{ContentId, HashProfile};
use id_core::stream_record::ChunkRecordId;
use id_store::media::{
    GC_GRACE_MS, MediaRecord, MediaRef, MediaSort, MediaStream, StreamEnd, derived_refcount,
    gc_eligible,
};
use id_store::stream_subscribe::StreamCursor;
use id_store::use_count_bounds::{CapabilityGrant, HostUseEnforcer, LocalUsePolicy, UseDecision};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_from_u16(seed: u16) -> Hash {
    let mut bytes = [0u8; 32];
    bytes[0..2].copy_from_slice(&seed.to_be_bytes());
    Hash::from_bytes(bytes)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Streaming arbitrary byte payloads in variable-sized frames through `MediaStream`
    /// must produce the exact same `MediaRef` as `MediaRef::for_bytes`.
    #[test]
    fn prop_media_stream_chunking_equals_direct_ref(
        payload in prop::collection::vec(any::<u8>(), 0..=512),
        chunk_sizes in prop::collection::vec(1usize..=64usize, 1..=16),
        width in 1u32..=4096u32,
        height in 1u32..=4096u32,
        created_at in any::<u64>(),
    ) {
        let mut stream = MediaStream::new(
            MediaSort::Image,
            "image/png",
            Some(width),
            Some(height),
            None,
            created_at,
            0,
        );

        let mut offset = 0usize;
        let mut idx = 0usize;
        while offset < payload.len() {
            let step = chunk_sizes[idx % chunk_sizes.len()];
            let end = (offset + step).min(payload.len());
            stream.grant_credit(1);
            prop_assert_eq!(stream.credit(), 1);
            stream.push_frame(&payload[offset..end]).unwrap();
            prop_assert_eq!(stream.credit(), 0);
            offset = end;
            idx += 1;
        }

        prop_assert_eq!(stream.buffered_bytes(), payload.as_slice());
        let streamed_ref = stream.finish_artifact().unwrap();
        prop_assert!(stream.is_terminated());
        prop_assert_eq!(stream.end(), Some(&StreamEnd::Artifact(streamed_ref.clone())));

        let direct_ref = MediaRef::for_bytes(
            MediaSort::Image,
            "image/png",
            &payload,
            Some(width),
            Some(height),
            None,
            created_at,
        )
        .unwrap();
        prop_assert_eq!(&streamed_ref, &direct_ref);
        prop_assert!(streamed_ref.verify_content(&payload).is_ok());
    }

    /// `derived_refcount` must count only non-removed records matching the target
    /// content hash, and `gc_eligible` must enforce `GC_GRACE_MS` without overflow.
    #[test]
    fn prop_derived_refcount_and_gc_grace_boundary(
        entries in prop::collection::vec((0u8..3u8, any::<bool>()), 0..=20),
        zero_since in any::<u64>(),
    ) {
        let blobs = [
            MediaRef::for_bytes(MediaSort::Image, "image/webp", b"blob-0", Some(1), Some(1), None, 10).unwrap(),
            MediaRef::for_bytes(MediaSort::Image, "image/webp", b"blob-1", Some(1), Some(1), None, 20).unwrap(),
            MediaRef::for_bytes(MediaSort::Image, "image/webp", b"blob-2", Some(1), Some(1), None, 30).unwrap(),
        ];

        let mut records = Vec::with_capacity(entries.len());
        let mut expected_live = [0usize; 3];
        for (idx, (blob_idx, removed)) in entries.into_iter().enumerate() {
            let bi = usize::from(blob_idx);
            if !removed {
                expected_live[bi] += 1;
            }
            records.push(MediaRecord {
                id: hash_from_u16(u16::try_from(idx + 1).unwrap()),
                author: [blob_idx; 32],
                media: blobs[bi].clone(),
                removal: if removed {
                    Some(hash_from_u16(u16::try_from(idx + 1000).unwrap()))
                } else {
                    None
                },
            });
        }

        for (bi, blob) in blobs.iter().enumerate() {
            prop_assert_eq!(derived_refcount(&records, blob.content), expected_live[bi]);
        }

        let boundary = zero_since.saturating_add(GC_GRACE_MS);
        prop_assert!(gc_eligible(zero_since, boundary));
        if boundary > 0 && zero_since <= u64::MAX - GC_GRACE_MS {
            prop_assert!(!gc_eligible(zero_since, boundary - 1));
        }
    }

    /// `HostUseEnforcer` must admit exactly `max_uses` operations, agree with `would_admit`,
    /// and refuse all subsequent uses with `DeniedLocalLimit { limit }`.
    #[test]
    fn prop_host_use_enforcer_bounds(
        max_uses in 0u64..=12u64,
        extra_attempts in 1usize..=5usize,
    ) {
        let grant = CapabilityGrant::new("grant-1", "media.stream", "actor-a");
        let mut enforcer = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(max_uses));

        for step in 0..max_uses {
            prop_assert!(enforcer.would_admit());
            let decision = enforcer.record_use();
            prop_assert_eq!(
                decision,
                UseDecision::Admitted {
                    used: step + 1,
                    remaining: Some(max_uses - step - 1),
                }
            );
        }

        for _ in 0..extra_attempts {
            prop_assert!(!enforcer.would_admit());
            prop_assert_eq!(
                enforcer.record_use(),
                UseDecision::DeniedLocalLimit { limit: max_uses }
            );
        }

        let mut unlimited = HostUseEnforcer::new(&grant, LocalUsePolicy::unlimited());
        for step in 0u64..4u64 {
            prop_assert!(unlimited.would_admit());
            prop_assert_eq!(
                unlimited.record_use(),
                UseDecision::Admitted {
                    used: step + 1,
                    remaining: None,
                }
            );
        }
    }

    /// `StreamCursor` must round-trip losslessly through canonical CBOR for both
    /// genesis (`sequence == 0, record_id == None`) and non-genesis positions.
    #[test]
    fn prop_stream_cursor_cbor_roundtrip(
        seq in 1u64..=1_000_000u64,
        digest in any::<[u8; 32]>(),
    ) {
        let genesis = StreamCursor::genesis();
        let g_bytes = genesis.canonical_bytes().unwrap();
        prop_assert_eq!(StreamCursor::decode(&g_bytes).unwrap(), genesis);

        let rec = ChunkRecordId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, digest));
        let cursor = StreamCursor::new(seq, Some(rec)).unwrap();
        let bytes = cursor.canonical_bytes().unwrap();
        let decoded = StreamCursor::decode(&bytes).unwrap();
        prop_assert_eq!(decoded, cursor);
        prop_assert_eq!(decoded.sequence(), seq);
        prop_assert_eq!(decoded.record_id(), Some(rec));
    }
}
