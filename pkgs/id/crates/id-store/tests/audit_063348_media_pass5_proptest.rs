//! Pass-5 property-based audit tests for `id_store::media`.
//!
//! Covers `MediaRef::for_bytes`, `MediaRef::check`, `MediaRef::verify_content`
//! roundtrip and tamper/size/oversize/sort-mismatch detection, `MediaStream`
//! backpressure credit windows, frame/cumulative ceilings, and single-end
//! termination, plus `gc_eligible` grace-window boundary semantics.

use id_store::media::{
    GC_GRACE_MS, MAX_MEDIA_BYTES, MAX_STREAM_FRAME_BYTES, MEDIA_KIND, MEDIA_REMOVAL_KIND,
    MediaError, MediaRef, MediaSort, MediaStream, StreamEnd, StreamError, gc_eligible,
    is_media_kind, is_media_removal_kind,
};
use proptest::prelude::*;

fn sort_strategy() -> impl Strategy<Value = MediaSort> {
    prop_oneof![
        Just(MediaSort::Image),
        Just(MediaSort::Audio),
        Just(MediaSort::Video),
    ]
}

proptest! {
    #[test]
    fn media_ref_roundtrip_and_tamper_or_length_mismatch_detection(
        sort in sort_strategy(),
        bytes in prop::collection::vec(any::<u8>(), 1..512),
        width in 1u32..4096u32,
        height in 1u32..4096u32,
        duration_ms in 1u64..600_000u64,
        created_at in any::<u64>(),
        flip_idx in any::<usize>(),
    ) {
        let (mime, w, h, dur) = match sort {
            MediaSort::Image => ("image/png", Some(width), Some(height), None),
            MediaSort::Audio => ("audio/ogg", None, None, Some(duration_ms)),
            MediaSort::Video => ("video/mp4", Some(width), Some(height), Some(duration_ms)),
        };

        let Ok(media_ref) = MediaRef::for_bytes(sort, mime, &bytes, w, h, dur, created_at) else {
            return Err(TestCaseError::fail("valid MediaRef::for_bytes should succeed"));
        };
        prop_assert!(media_ref.check().is_ok());
        prop_assert!(media_ref.verify_content(&bytes).is_ok());
        prop_assert_eq!(media_ref.size, u64::try_from(bytes.len()).unwrap_or(u64::MAX));

        // Mutating one byte fails hash verification.
        let mut tampered = bytes.clone();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0xFF;
        prop_assert!(matches!(
            media_ref.verify_content(&tampered),
            Err(MediaError::Hash)
        ));

        // Truncating fails size verification.
        let truncated = &bytes[..bytes.len().saturating_sub(1)];
        let size_err = matches!(
            media_ref.verify_content(truncated),
            Err(MediaError::Size { .. })
        );
        prop_assert!(size_err);
    }

    #[test]
    fn media_ref_check_rejects_oversize_and_inconsistent_sort_metadata(
        extra in 1u64..10_000u64,
        duration_ms in 1u64..10_000u64,
        width in 1u32..1_000u32,
    ) {
        let Ok(mut img) = MediaRef::for_bytes(
            MediaSort::Image,
            "image/png",
            b"abc",
            Some(10),
            Some(10),
            None,
            0,
        ) else {
            return Ok(());
        };

        // Oversize refused first.
        img.size = MAX_MEDIA_BYTES.saturating_add(extra);
        let oversize_err = matches!(img.check(), Err(MediaError::Oversize { .. }));
        prop_assert!(oversize_err);

        // Duration on Image is BadArgs.
        img.size = 3;
        img.duration_ms = Some(duration_ms);
        prop_assert!(matches!(img.check(), Err(MediaError::BadArgs(_))));

        // Wrong prefix is BadArgs.
        img.duration_ms = None;
        img.media_type = "audio/ogg".to_owned();
        prop_assert!(matches!(img.check(), Err(MediaError::BadArgs(_))));

        // Dimensions on Audio is BadArgs.
        let audio_with_dims = MediaRef::for_bytes(
            MediaSort::Audio,
            "audio/ogg",
            b"abc",
            Some(width),
            Some(width),
            Some(duration_ms),
            0,
        );
        prop_assert!(matches!(audio_with_dims, Err(MediaError::BadArgs(_))));
    }

    #[test]
    fn media_stream_enforces_credit_ceiling_and_single_end(
        chunks in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..64), 1..6),
        created_at in any::<u64>(),
    ) {
        let mut stream = MediaStream::new(
            MediaSort::Image,
            "image/png",
            Some(64),
            Some(64),
            None,
            created_at,
            0,
        );
        // Ceiling never rises above MAX_MEDIA_BYTES.
        stream = stream.with_ceiling(MAX_MEDIA_BYTES.saturating_add(1_024));
        prop_assert_eq!(stream.ceiling(), MAX_MEDIA_BYTES);

        // Zero credit triggers Backpressure.
        prop_assert!(matches!(
            stream.push_frame(&chunks[0]),
            Err(StreamError::Backpressure)
        ));

        stream.grant_credit(chunks.len());
        let mut expected = Vec::new();
        for chunk in &chunks {
            prop_assert!(stream.push_frame(chunk).is_ok());
            expected.extend_from_slice(chunk);
        }
        prop_assert_eq!(stream.buffered_bytes(), expected.as_slice());
        prop_assert!(!stream.is_terminated());

        let Ok(media_ref) = stream.finish_artifact() else {
            return Err(TestCaseError::fail("finish_artifact should succeed"));
        };
        prop_assert!(stream.is_terminated());
        prop_assert!(matches!(stream.end(), Some(StreamEnd::Artifact(_))));
        prop_assert!(media_ref.verify_content(&expected).is_ok());

        // Second termination or frame push fails with AlreadyEnded.
        prop_assert!(matches!(
            stream.finish_artifact(),
            Err(StreamError::AlreadyEnded)
        ));
        prop_assert!(matches!(
            stream.finish_discarded("late"),
            Err(StreamError::AlreadyEnded)
        ));
    }

    #[test]
    fn gc_eligible_and_kind_predicates_hold(
        zero_since in 0u64..(u64::MAX - GC_GRACE_MS - 1_000),
        delta in 0u64..10_000u64,
    ) {
        let exact = zero_since.saturating_add(GC_GRACE_MS);
        prop_assert!(gc_eligible(zero_since, exact));
        prop_assert!(gc_eligible(zero_since, exact.saturating_add(delta)));
        if delta > 0 && delta <= GC_GRACE_MS {
            prop_assert!(!gc_eligible(zero_since, exact.saturating_sub(delta)));
        }
        prop_assert!(is_media_kind(MEDIA_KIND));
        prop_assert!(!is_media_kind(MEDIA_REMOVAL_KIND));
        prop_assert!(is_media_removal_kind(MEDIA_REMOVAL_KIND));
        prop_assert!(!is_media_removal_kind(MEDIA_KIND));
    }
}

#[test]
fn oversized_stream_frame_is_rejected() {
    let mut stream = MediaStream::new(MediaSort::Audio, "audio/ogg", None, None, Some(10), 0, 1);
    let too_big = vec![0u8; MAX_STREAM_FRAME_BYTES + 1];
    assert!(matches!(
        stream.push_frame(&too_big),
        Err(StreamError::FrameTooLarge { .. })
    ));
}
