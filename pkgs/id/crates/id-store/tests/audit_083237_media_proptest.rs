#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::media` (run 083237, Refs #4405, #20785).

use id_store::media::{
    GC_GRACE_MS, MAX_MEDIA_BYTES, MAX_STREAM_FRAME_BYTES, MEDIA_KIND, MEDIA_REMOVAL_KIND,
    MediaError, MediaRecord, MediaRef, MediaSort, MediaStream, StreamEnd, StreamError,
    derived_refcount, gc_eligible, is_media_kind, is_media_removal_kind,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_subtype() -> impl Strategy<Value = String> {
    "[a-z0-9.+-]{1,16}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn media_ref_roundtrip_verification_and_sort_constraints(
        subtype in arb_subtype(),
        bytes in prop::collection::vec(any::<u8>(), 1..=128),
        width in 1u32..=4096,
        height in 1u32..=4096,
        duration_ms in 1u64..=600_000,
        created_at in any::<u64>(),
        flip_idx in 0usize..128,
    ) {
        prop_assert!(is_media_kind(MEDIA_KIND));
        prop_assert!(!is_media_kind(MEDIA_REMOVAL_KIND));
        prop_assert!(is_media_removal_kind(MEDIA_REMOVAL_KIND));
        prop_assert!(!is_media_removal_kind(MEDIA_KIND));

        let img_mime = format!("image/{subtype}");
        let img = MediaRef::for_bytes(
            MediaSort::Image,
            &img_mime,
            &bytes,
            Some(width),
            Some(height),
            None,
            created_at,
        )
        .unwrap();
        prop_assert!(img.verify_content(&bytes).is_ok());
        let blob_hash = img.blob_hash();
        prop_assert_eq!(blob_hash.as_bytes(), img.content.as_bytes());

        let mut wrong_len = bytes.clone();
        wrong_len.push(0);
        prop_assert!(
            matches!(
                img.verify_content(&wrong_len),
                Err(MediaError::Size { .. })
            ),
            "expected Size error for a length-mismatched image"
        );

        let mut flipped = bytes.clone();
        let idx = flip_idx % flipped.len();
        flipped[idx] ^= 0x01;
        prop_assert_eq!(img.verify_content(&flipped), Err(MediaError::Hash));

        let mut oversize = img.clone();
        oversize.size = MAX_MEDIA_BYTES + 1;
        prop_assert!(
            matches!(oversize.check(), Err(MediaError::Oversize { .. })),
            "expected Oversize error"
        );

        // Image cannot carry duration_ms
        prop_assert!(matches!(
            MediaRef::for_bytes(
                MediaSort::Image,
                &img_mime,
                &bytes,
                Some(width),
                Some(height),
                Some(duration_ms),
                created_at,
            ),
            Err(MediaError::BadArgs(_))
        ));

        // Audio cannot carry dimensions
        let audio_mime = format!("audio/{subtype}");
        prop_assert!(matches!(
            MediaRef::for_bytes(
                MediaSort::Audio,
                &audio_mime,
                &bytes,
                Some(width),
                Some(height),
                Some(duration_ms),
                created_at,
            ),
            Err(MediaError::BadArgs(_))
        ));

        // Half-given dimensions are rejected
        let video_mime = format!("video/{subtype}");
        prop_assert!(matches!(
            MediaRef::for_bytes(
                MediaSort::Video,
                &video_mime,
                &bytes,
                Some(width),
                None,
                Some(duration_ms),
                created_at,
            ),
            Err(MediaError::BadArgs(_))
        ));
    }

    #[test]
    fn derived_refcount_and_gc_grace_invariants(
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        removed_flags in prop::collection::vec(any::<bool>(), 0..=12),
        zero_ref_since in 0u64..(u64::MAX - GC_GRACE_MS),
        delta in 0u64..=(GC_GRACE_MS * 2),
    ) {
        let media = MediaRef::for_bytes(
            MediaSort::Audio,
            "audio/ogg",
            &payload,
            None,
            None,
            Some(1000),
            1234,
        )
        .unwrap();
        let records: Vec<MediaRecord> = removed_flags
            .iter()
            .enumerate()
            .map(|(i, &removed)| {
                let mut id_bytes = [0u8; 32];
                id_bytes[0] = i as u8;
                MediaRecord {
                    id: Hash::from_bytes(id_bytes),
                    author: [1u8; 32],
                    media: media.clone(),
                    removal: removed.then_some(Hash::from_bytes([9u8; 32])),
                }
            })
            .collect();

        let expected_live = removed_flags.iter().filter(|&&r| !r).count();
        prop_assert_eq!(derived_refcount(&records, media.content), expected_live);

        let now = zero_ref_since.saturating_add(delta);
        prop_assert_eq!(gc_eligible(zero_ref_since, now), delta >= GC_GRACE_MS);
    }

    #[test]
    fn media_stream_enforces_ceiling_backpressure_and_single_end(
        chunks in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=32), 1..=6),
        extra_frame in prop::collection::vec(any::<u8>(), 1..=32),
        created_at in any::<u64>(),
    ) {
        let total_len: u64 = chunks.iter().map(|c| c.len() as u64).sum();
        let mut stream = MediaStream::new(
            MediaSort::Video,
            "video/mp4",
            Some(640),
            Some(480),
            Some(5000),
            created_at,
            0,
        )
        .with_ceiling(total_len);

        prop_assert_eq!(stream.ceiling(), total_len);
        prop_assert_eq!(stream.credit(), 0);

        // Zero credit triggers Backpressure without buffering
        prop_assert_eq!(stream.push_frame(&chunks[0]), Err(StreamError::Backpressure));
        prop_assert!(stream.buffered_bytes().is_empty());

        // Oversize single frame (> MAX_STREAM_FRAME_BYTES) fails before credit check
        let huge = vec![0u8; MAX_STREAM_FRAME_BYTES + 1];
        prop_assert!(
            matches!(
                stream.push_frame(&huge),
                Err(StreamError::FrameTooLarge { .. })
            ),
            "expected FrameTooLarge for an oversize frame"
        );

        stream.grant_credit(chunks.len());
        let mut expected = Vec::new();
        for chunk in &chunks {
            stream.push_frame(chunk).unwrap();
            expected.extend_from_slice(chunk);
        }
        prop_assert_eq!(stream.buffered_bytes(), expected.as_slice());
        prop_assert_eq!(stream.credit(), 0);

        // Exceeding cumulative ceiling is refused without changing buffer or ending stream
        stream.grant_credit(1);
        prop_assert!(
            matches!(
                stream.push_frame(&extra_frame),
                Err(StreamError::Media(MediaError::Oversize { .. }))
            ),
            "expected Media Oversize over the cumulative ceiling"
        );
        prop_assert_eq!(stream.buffered_bytes(), expected.as_slice());
        prop_assert!(!stream.is_terminated());

        let artifact = stream.finish_artifact().unwrap();
        prop_assert!(stream.is_terminated());
        prop_assert_eq!(stream.end(), Some(&StreamEnd::Artifact(artifact.clone())));
        prop_assert_eq!(
            artifact,
            MediaRef::for_bytes(
                MediaSort::Video,
                "video/mp4",
                &expected,
                Some(640),
                Some(480),
                Some(5000),
                created_at,
            )
            .unwrap()
        );

        prop_assert_eq!(stream.push_frame(&[1u8]), Err(StreamError::AlreadyEnded));
        prop_assert_eq!(stream.finish_artifact(), Err(StreamError::AlreadyEnded));
        prop_assert_eq!(stream.finish_discarded("late"), Err(StreamError::AlreadyEnded));
    }
}
