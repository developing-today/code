//! Pass-4 property-based audit tests for `id_store::media`.
//!
//! Refs #2342.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::documents::MAX_MEDIA_TYPE_BYTES;
use id_store::media::{
    GC_GRACE_MS, MAX_MEDIA_BYTES, MAX_STREAM_FRAME_BYTES, MEDIA_KIND, MEDIA_REMOVAL_KIND,
    MediaError, MediaRef, MediaSort, MediaStream, StreamEnd, StreamError, gc_eligible,
    is_media_kind, is_media_removal_kind,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn media_sort_strategy() -> impl Strategy<Value = MediaSort> {
    prop_oneof![
        Just(MediaSort::Image),
        Just(MediaSort::Audio),
        Just(MediaSort::Video),
    ]
}

fn subtype_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9.+-]{0,20}"
}

#[test]
fn kind_predicates_and_sort_prefixes_are_exact() {
    assert!(is_media_kind(MEDIA_KIND));
    assert!(!is_media_kind(MEDIA_REMOVAL_KIND));
    assert!(is_media_removal_kind(MEDIA_REMOVAL_KIND));
    assert!(!is_media_removal_kind(MEDIA_KIND));

    assert_eq!(MediaSort::Image.cap_name(), "media.image");
    assert_eq!(MediaSort::Audio.cap_name(), "media.audio");
    assert_eq!(MediaSort::Video.cap_name(), "media.video");
    assert_eq!(MediaSort::Image.media_type_prefix(), "image/");
    assert_eq!(MediaSort::Audio.media_type_prefix(), "audio/");
    assert_eq!(MediaSort::Video.media_type_prefix(), "video/");
}

proptest! {
    #[test]
    fn media_ref_round_trip_verify_and_tamper_detection(
        sort in media_sort_strategy(),
        subtype in subtype_strategy(),
        payload in proptest::collection::vec(any::<u8>(), 1..=2048),
        w in 1u32..=4096u32,
        h in 1u32..=4096u32,
        dur in 0u64..=3_600_000u64,
        created_at in any::<u64>(),
        flip_idx in any::<usize>(),
    ) {
        let mime = format!("{}{subtype}", sort.media_type_prefix());
        let (width, height, duration_ms) = match sort {
            MediaSort::Image => (Some(w), Some(h), None),
            MediaSort::Audio => (None, None, Some(dur)),
            MediaSort::Video => (Some(w), Some(h), Some(dur)),
        };

        let media = MediaRef::for_bytes(sort, &mime, &payload, width, height, duration_ms, created_at)
            .unwrap();
        prop_assert_eq!(media.size, payload.len() as u64);
        prop_assert!(media.check().is_ok());
        prop_assert!(media.verify_content(&payload).is_ok());
        let blob_hash = media.blob_hash();
        prop_assert_eq!(blob_hash.as_bytes(), media.content.as_bytes());

        // Serde JSON round-trip preserves equality.
        let encoded = serde_json::to_string(&media).unwrap();
        let decoded: MediaRef = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, media.clone());

        // Mutating one byte triggers MediaError::Hash.
        let mut flipped = payload.clone();
        let idx = flip_idx % flipped.len();
        flipped[idx] ^= 0x01;
        prop_assert_eq!(media.verify_content(&flipped), Err(MediaError::Hash));

        // Truncating triggers MediaError::Size.
        let truncated = &payload[..payload.len() - 1];
        prop_assert_eq!(
            media.verify_content(truncated),
            Err(MediaError::Size {
                named: payload.len() as u64,
                actual: (payload.len() - 1) as u64,
            })
        );
    }

    #[test]
    fn media_ref_check_rejects_oversize_and_inconsistent_metadata(
        excess in 1u64..=1_000_000u64,
        w in 1u32..=1024u32,
        h in 1u32..=1024u32,
        dur in 1u64..=60_000u64,
    ) {
        let oversize = MediaRef {
            sort: MediaSort::Image,
            media_type: "image/png".to_owned(),
            content: Hash::digest(b""),
            size: MAX_MEDIA_BYTES.saturating_add(excess),
            width: Some(w),
            height: Some(h),
            duration_ms: None,
            created_at: 0,
        };
        prop_assert!(matches!(oversize.check(), Err(MediaError::Oversize { .. })), "assertion failed");

        // Zero width or height is rejected.
        let zero_dim = MediaRef::for_bytes(MediaSort::Image, "image/png", b"x", Some(0), Some(h), None, 0);
        prop_assert!(matches!(zero_dim, Err(MediaError::BadArgs(_))));

        // Half-given dimensions are rejected.
        let half_dim = MediaRef::for_bytes(MediaSort::Image, "image/png", b"x", Some(w), None, None, 0);
        prop_assert!(matches!(half_dim, Err(MediaError::BadArgs(_))));

        // Audio with dimensions is rejected.
        let audio_dim = MediaRef::for_bytes(MediaSort::Audio, "audio/ogg", b"x", Some(w), Some(h), Some(dur), 0);
        prop_assert!(matches!(audio_dim, Err(MediaError::BadArgs(_))));

        // Image with duration is rejected.
        let image_dur = MediaRef::for_bytes(MediaSort::Image, "image/png", b"x", Some(w), Some(h), Some(dur), 0);
        prop_assert!(matches!(image_dur, Err(MediaError::BadArgs(_))));

        // Prefix mismatch is rejected.
        let wrong_prefix = MediaRef::for_bytes(MediaSort::Video, "image/png", b"x", Some(w), Some(h), Some(dur), 0);
        prop_assert!(matches!(wrong_prefix, Err(MediaError::BadArgs(_))));

        // Media type exceeding MAX_MEDIA_TYPE_BYTES is rejected.
        let long_mime = format!("image/{}", "a".repeat(MAX_MEDIA_TYPE_BYTES));
        let too_long = MediaRef::for_bytes(MediaSort::Image, &long_mime, b"x", Some(w), Some(h), None, 0);
        prop_assert!(matches!(too_long, Err(MediaError::MediaType(_))));
    }

    #[test]
    fn gc_eligible_is_monotonic_and_overflow_safe(
        zero_since in any::<u64>(),
        now in any::<u64>(),
    ) {
        let expected = now >= zero_since.saturating_add(GC_GRACE_MS);
        prop_assert_eq!(gc_eligible(zero_since, now), expected);
        if gc_eligible(zero_since, now) {
            let later = now.saturating_add(1);
            prop_assert!(gc_eligible(zero_since, later));
        }
    }

    #[test]
    fn media_stream_assembly_credit_and_ceiling_invariants(
        frames in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..=256), 1..=8),
        initial_credit in 0usize..=4usize,
        created_at in any::<u64>(),
    ) {
        let total_len: usize = frames.iter().map(Vec::len).sum();
        let ceiling_cap = (total_len as u64).saturating_add(16);

        let mut stream = MediaStream::new(
            MediaSort::Audio,
            "audio/opus",
            None,
            None,
            Some(1000),
            created_at,
            initial_credit,
        )
        .with_ceiling(ceiling_cap)
        // Trying to loosen the ceiling above current value must clamp.
        .with_ceiling(MAX_MEDIA_BYTES.saturating_add(1024));

        prop_assert_eq!(stream.ceiling(), ceiling_cap.min(MAX_MEDIA_BYTES));

        let mut expected = Vec::new();
        for frame in &frames {
            if stream.credit() == 0 {
                let before_len = stream.buffered_bytes().len();
                prop_assert_eq!(stream.push_frame(frame), Err(StreamError::Backpressure));
                prop_assert_eq!(stream.buffered_bytes().len(), before_len);
                stream.grant_credit(1);
            }
            stream.push_frame(frame).unwrap();
            expected.extend_from_slice(frame);
        }

        // Frame exceeding MAX_STREAM_FRAME_BYTES is refused without mutating state.
        let before_credit = stream.credit();
        let before_len = stream.buffered_bytes().len();
        let huge = vec![0u8; MAX_STREAM_FRAME_BYTES + 1];
        prop_assert!(matches!(
            stream.push_frame(&huge),
            Err(StreamError::FrameTooLarge { .. })
        ), "assertion failed");
        prop_assert_eq!(stream.credit(), before_credit);
        prop_assert_eq!(stream.buffered_bytes().len(), before_len);

        let artifact = stream.finish_artifact().unwrap();
        let direct = MediaRef::for_bytes(
            MediaSort::Audio,
            "audio/opus",
            &expected,
            None,
            None,
            Some(1000),
            created_at,
        )
        .unwrap();
        prop_assert_eq!(&artifact, &direct);
        prop_assert!(stream.is_terminated());
        prop_assert_eq!(stream.end(), Some(&StreamEnd::Artifact(artifact)));
        prop_assert_eq!(stream.push_frame(b"late"), Err(StreamError::AlreadyEnded));
        prop_assert_eq!(stream.finish_discarded("late"), Err(StreamError::AlreadyEnded));
    }

    #[test]
    fn media_stream_discard_and_disconnect_drop_buffered_bytes(
        frame in proptest::collection::vec(any::<u8>(), 1..=256),
        reason in "[a-z_]{1,16}",
        use_disconnect in any::<bool>(),
    ) {
        let mut stream = MediaStream::new(MediaSort::Image, "image/webp", Some(4), Some(4), None, 1, 2);
        stream.push_frame(&frame).unwrap();
        prop_assert_eq!(stream.buffered_bytes(), frame.as_slice());

        if use_disconnect {
            stream.disconnect();
            prop_assert_eq!(stream.end(), Some(&StreamEnd::Discarded("disconnect".to_owned())));
        } else {
            stream.finish_discarded(&reason).unwrap();
            prop_assert_eq!(stream.end(), Some(&StreamEnd::Discarded(reason)));
        }
        prop_assert!(stream.buffered_bytes().is_empty());
        prop_assert!(stream.is_terminated());
        prop_assert_eq!(stream.finish_artifact(), Err(StreamError::AlreadyEnded));
    }
}
