//! Property-based tests for `media` artifact validation, derived refcounts,
//! GC grace boundaries, and `MediaStream` credit/ceiling invariants
//! (Refs #2342, #4405, #20785).
//!
//! Validates:
//! - `MediaRef::for_bytes`, `check`, `verify_content`, and `blob_hash` BLAKE3
//!   integrity across `Image`, `Audio`, and `Video` sorts, including exact
//!   single-bit content tamper (`MediaError::Hash`), length mismatch
//!   (`MediaError::Size`), and `MAX_MEDIA_BYTES + 1` header rejection
//!   (`MediaError::Oversize`).
//! - `derived_refcount` exact counting of live (unremoved) records matching a
//!   content hash, invariant under record permutation.
//! - `gc_eligible` exact threshold at `zero_ref_since_ms.saturating_add(GC_GRACE_MS)`
//!   including overflow saturation near `u64::MAX`.
//! - `MediaStream` credit-window backpressure (`StreamError::Backpressure`),
//!   oversized frame rejection (`StreamError::FrameTooLarge`), tightening-only
//!   `with_ceiling`, `finish_artifact` BLAKE3 assembly parity, and single-end
//!   enforcement (`StreamError::AlreadyEnded`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use id_store::media::{
    GC_GRACE_MS, MAX_MEDIA_BYTES, MAX_STREAM_FRAME_BYTES, MEDIA_KIND, MEDIA_REMOVAL_KIND,
    MediaError, MediaRecord, MediaRef, MediaSort, MediaStream, StreamEnd, StreamError,
    derived_refcount, gc_eligible, is_media_kind, is_media_removal_kind,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn media_sort_strategy() -> BoxedStrategy<MediaSort> {
    prop_oneof![
        Just(MediaSort::Image),
        Just(MediaSort::Audio),
        Just(MediaSort::Video),
    ]
    .boxed()
}

fn valid_mime_for(sort: MediaSort) -> &'static str {
    match sort {
        MediaSort::Image => "image/png",
        MediaSort::Audio => "audio/ogg",
        MediaSort::Video => "video/mp4",
    }
}

fn valid_dims_for(sort: MediaSort) -> (Option<u32>, Option<u32>, Option<u64>) {
    match sort {
        MediaSort::Image => (Some(64), Some(48), None),
        MediaSort::Audio => (None, None, Some(1500)),
        MediaSort::Video => (Some(128), Some(72), Some(3000)),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `MediaRef::for_bytes` must verify its own bytes, match `iroh_blobs::Hash`,
    /// reject single-bit content tampers (`Hash`) and length changes (`Size`),
    /// and refuse `MAX_MEDIA_BYTES + 1` at the header (`Oversize`).
    #[test]
    fn prop_media_ref_integrity_and_oversize_guards(
        sort in media_sort_strategy(),
        bytes in prop::collection::vec(any::<u8>(), 1..=512),
        flip_idx in any::<usize>(),
        created_at in any::<u64>(),
    ) {
        prop_assert!(is_media_kind(MEDIA_KIND));
        prop_assert!(!is_media_kind(MEDIA_REMOVAL_KIND));
        prop_assert!(is_media_removal_kind(MEDIA_REMOVAL_KIND));
        prop_assert!(!is_media_removal_kind(MEDIA_KIND));

        let mime = valid_mime_for(sort);
        let (w, h, dur) = valid_dims_for(sort);
        let media = MediaRef::for_bytes(sort, mime, &bytes, w, h, dur, created_at).unwrap();

        prop_assert!(media.check().is_ok());
        prop_assert!(media.verify_content(&bytes).is_ok());
        prop_assert_eq!(media.blob_hash(), iroh_blobs::Hash::new(&bytes));
        prop_assert!(media.media_type.starts_with(sort.media_type_prefix()));
        prop_assert!(!sort.cap_name().is_empty());

        // Single-bit flip preserves length and must fail with MediaError::Hash.
        let mut tampered = bytes.clone();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0x01;
        prop_assert_eq!(media.verify_content(&tampered), Err(MediaError::Hash));

        // Truncated bytes must fail with MediaError::Size.
        prop_assert!(
            matches!(
                media.verify_content(&bytes[..bytes.len() - 1]),
                Err(MediaError::Size { .. })
            ),
            "expected MediaError::Size"
        );

        // Header size > MAX_MEDIA_BYTES fails check() before any bytes move.
        let oversize = MediaRef {
            size: MAX_MEDIA_BYTES + 1,
            ..media
        };
        prop_assert_eq!(
            oversize.check(),
            Err(MediaError::Oversize {
                named: MAX_MEDIA_BYTES + 1,
                max: MAX_MEDIA_BYTES,
            })
        );
    }

    /// `derived_refcount` must equal the exact number of unremoved records
    /// pointing to `target_hash` regardless of record order, and `gc_eligible`
    /// must hold iff `now_ms >= zero_ref_since_ms.saturating_add(GC_GRACE_MS)`.
    #[test]
    fn prop_derived_refcount_permutation_and_gc_grace_boundary(
        target_bytes in prop::collection::vec(any::<u8>(), 1..=64),
        other_bytes in prop::collection::vec(any::<u8>(), 1..=64),
        flags in prop::collection::vec((any::<bool>(), any::<bool>()), 0..=16),
        zero_since in any::<u64>(),
        now_ms in any::<u64>(),
    ) {
        let target_ref = MediaRef::for_bytes(
            MediaSort::Image,
            "image/png",
            &target_bytes,
            Some(4),
            Some(4),
            None,
            100,
        )
        .unwrap();
        let other_ref = MediaRef::for_bytes(
            MediaSort::Audio,
            "audio/ogg",
            &other_bytes,
            None,
            None,
            Some(50),
            100,
        )
        .unwrap();

        let mut records = Vec::with_capacity(flags.len());
        let mut expected = 0usize;
        for (i, (is_target, is_removed)) in flags.into_iter().enumerate() {
            let media = if is_target {
                target_ref.clone()
            } else {
                other_ref.clone()
            };
            if media.content == target_ref.content && !is_removed {
                expected += 1;
            }
            records.push(MediaRecord {
                id: Hash::digest([i as u8]),
                author: [1u8; 32],
                media,
                removal: if is_removed {
                    Some(Hash::digest([200u8.wrapping_add(i as u8)]))
                } else {
                    None
                },
            });
        }

        prop_assert_eq!(derived_refcount(records.iter(), target_ref.content), expected);
        records.reverse();
        prop_assert_eq!(derived_refcount(records.iter(), target_ref.content), expected);

        let expected_gc = now_ms >= zero_since.saturating_add(GC_GRACE_MS);
        prop_assert_eq!(gc_eligible(zero_since, now_ms), expected_gc);
        if zero_since <= u64::MAX - GC_GRACE_MS {
            prop_assert!(gc_eligible(zero_since, zero_since + GC_GRACE_MS));
            if GC_GRACE_MS > 0 {
                prop_assert!(!gc_eligible(zero_since, zero_since + GC_GRACE_MS - 1));
            }
        }
    }

    /// `MediaStream` must enforce credit-window backpressure, tightening-only
    /// byte ceilings, exact assembled-byte hashing in `finish_artifact`, and
    /// single-end immutability (`AlreadyEnded`).
    #[test]
    fn prop_media_stream_credit_ceiling_and_artifact_assembly(
        chunks in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=64), 1..=6),
        created_at in any::<u64>(),
    ) {
        let total_len: usize = chunks.iter().map(Vec::len).sum();
        let mut assembled = Vec::with_capacity(total_len);
        for c in &chunks {
            assembled.extend_from_slice(c);
        }

        // Ceiling can only tighten, never loosen above MAX_MEDIA_BYTES.
        let mut stream = MediaStream::new(
            MediaSort::Image,
            "image/png",
            Some(10),
            Some(10),
            None,
            created_at,
            0,
        )
        .with_ceiling(MAX_MEDIA_BYTES.saturating_add(999));
        prop_assert_eq!(stream.ceiling(), MAX_MEDIA_BYTES);

        // Zero credit must fail with Backpressure.
        prop_assert_eq!(stream.push_frame(&chunks[0]), Err(StreamError::Backpressure));

        // Oversized single frame must fail with FrameTooLarge even with credit.
        stream.grant_credit(1);
        let huge = vec![0u8; MAX_STREAM_FRAME_BYTES + 1];
        prop_assert_eq!(
            stream.push_frame(&huge),
            Err(StreamError::FrameTooLarge {
                size: MAX_STREAM_FRAME_BYTES + 1,
                max: MAX_STREAM_FRAME_BYTES,
            })
        );

        // Grant exact credit for all chunks and push.
        stream.grant_credit(chunks.len());
        for c in &chunks {
            stream.push_frame(c).unwrap();
        }
        prop_assert_eq!(stream.buffered_bytes(), assembled.as_slice());
        prop_assert!(!stream.is_terminated());

        let artifact = stream.finish_artifact().unwrap();
        prop_assert!(stream.is_terminated());
        prop_assert_eq!(stream.end(), Some(&StreamEnd::Artifact(artifact.clone())));
        prop_assert!(artifact.verify_content(&assembled).is_ok());
        prop_assert_eq!(artifact.size, assembled.len() as u64);

        // Second termination or frame push after end must fail with AlreadyEnded.
        prop_assert_eq!(stream.finish_artifact(), Err(StreamError::AlreadyEnded));
        prop_assert_eq!(stream.finish_discarded("late"), Err(StreamError::AlreadyEnded));
        prop_assert_eq!(stream.push_frame(b"x"), Err(StreamError::AlreadyEnded));
    }
}
