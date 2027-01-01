//! Property-based tests for `id_store::media` (issue #2342).
//!
//! Covers `MediaSort` capability/prefix mapping, `MediaRef` validation and
//! content/blob-hash verification, `serde_json` round-trip with
//! `deny_unknown_fields`, `derived_refcount` permutation invariance,
//! `gc_eligible` grace-period boundaries, and `MediaStream` framing,
//! ceiling, credit-window, backpressure, refusal non-mutation, and
//! terminal-state invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use p2panda_core::Hash;
use proptest::prelude::*;

use id_store::documents::MAX_MEDIA_TYPE_BYTES;
use id_store::media::{
    GC_GRACE_MS, MAX_MEDIA_BYTES, MAX_STREAM_FRAME_BYTES, MEDIA_KIND, MEDIA_REMOVAL_KIND,
    MediaError, MediaRecord, MediaRef, MediaSort, MediaStream, StreamEnd, StreamError,
    derived_refcount, gc_eligible, is_media_kind, is_media_removal_kind,
};

fn media_sort_strategy() -> impl Strategy<Value = MediaSort> {
    prop_oneof![
        Just(MediaSort::Image),
        Just(MediaSort::Audio),
        Just(MediaSort::Video),
    ]
}

fn valid_subtype_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9.+-]{0,24}"
}

fn valid_media_type(sort: MediaSort, subtype: &str) -> String {
    format!("{}{subtype}", sort.media_type_prefix())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn media_sort_cap_and_prefix_and_kind_predicates(
        sort in media_sort_strategy(),
        other_kind in "[a-z.]{0,32}",
    ) {
        prop_assert!(sort.cap_name().starts_with("media."));
        prop_assert!(sort.media_type_prefix().ends_with('/'));
        prop_assert!(is_media_kind(MEDIA_KIND));
        prop_assert!(!is_media_kind(MEDIA_REMOVAL_KIND));
        prop_assert!(is_media_removal_kind(MEDIA_REMOVAL_KIND));
        prop_assert!(!is_media_removal_kind(MEDIA_KIND));
        prop_assert_eq!(is_media_kind(&other_kind), other_kind == MEDIA_KIND);
        prop_assert_eq!(
            is_media_removal_kind(&other_kind),
            other_kind == MEDIA_REMOVAL_KIND
        );
    }

    #[test]
    fn media_ref_round_trips_verify_blob_hash_and_json(
        sort in media_sort_strategy(),
        subtype in valid_subtype_strategy(),
        bytes in prop::collection::vec(any::<u8>(), 0..=512),
        w in 1_u32..=8192_u32,
        h in 1_u32..=8192_u32,
        dur in 0_u64..=86_400_000_u64,
        created_at in any::<u64>(),
    ) {
        let media_type = valid_media_type(sort, &subtype);
        let (width, height, duration_ms) = match sort {
            MediaSort::Image => (Some(w), Some(h), None),
            MediaSort::Audio => (None, None, Some(dur)),
            MediaSort::Video => (Some(w), Some(h), Some(dur)),
        };

        let media = MediaRef::for_bytes(
            sort,
            &media_type,
            &bytes,
            width,
            height,
            duration_ms,
            created_at,
        )
        .unwrap();

        prop_assert!(media.check().is_ok());
        prop_assert!(media.verify_content(&bytes).is_ok());
        prop_assert_eq!(media.blob_hash(), iroh_blobs::Hash::new(&bytes));
        prop_assert_eq!(media.size, u64::try_from(bytes.len()).unwrap_or(u64::MAX));

        // Mutating one byte keeps length equal and must fail with MediaError::Hash.
        if !bytes.is_empty() {
            let mut mutated = bytes.clone();
            mutated[0] ^= 0xFF;
            prop_assert_eq!(media.verify_content(&mutated), Err(MediaError::Hash));
        }

        // Appending a byte must fail size check before hashing.
        let mut longer = bytes.clone();
        longer.push(0x42);
        let matched = matches!(
            media.verify_content(&longer),
            Err(MediaError::Size { named, actual })
                if named == media.size && actual == media.size + 1
        );
        prop_assert!(matched);

        // JSON round-trip and deny_unknown_fields enforcement.
        let json = serde_json::to_string(&media).unwrap();
        let decoded: MediaRef = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, media);

        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        if let Some(obj) = value.as_object_mut() {
            obj.insert("unexpected_extra_field".to_owned(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<MediaRef>(value).is_err());
    }

    #[test]
    fn media_ref_check_rejects_oversize_bad_mime_and_sort_mismatches(
        sort in media_sort_strategy(),
        subtype in valid_subtype_strategy(),
        extra_bytes in 1_u64..=10_000_000_u64,
        dim in 1_u32..=4096_u32,
        dur in any::<u64>(),
    ) {
        let valid_type = valid_media_type(sort, &subtype);
        let base = MediaRef::for_bytes(sort, &valid_type, b"sample", None, None, None, 1).unwrap();

        // Oversize check runs first and refuses above MAX_MEDIA_BYTES.
        let oversize = MediaRef {
            size: MAX_MEDIA_BYTES.saturating_add(extra_bytes),
            ..base.clone()
        };
        prop_assert_eq!(
            oversize.check(),
            Err(MediaError::Oversize {
                named: oversize.size,
                max: MAX_MEDIA_BYTES,
            })
        );

        // Empty and over-cap media_type are rejected as MediaError::MediaType.
        let empty_mt = MediaRef {
            media_type: String::new(),
            ..base.clone()
        };
        prop_assert!(matches!(empty_mt.check(), Err(MediaError::MediaType(_))));

        let long_mt = MediaRef {
            media_type: format!("{}{}", sort.media_type_prefix(), "a".repeat(MAX_MEDIA_TYPE_BYTES)),
            ..base.clone()
        };
        prop_assert!(matches!(long_mt.check(), Err(MediaError::MediaType(_))));

        // NFD (non-NFC) media type is rejected.
        let nfd_mt = MediaRef {
            media_type: format!("{}e\u{0301}", sort.media_type_prefix()),
            ..base.clone()
        };
        prop_assert!(matches!(nfd_mt.check(), Err(MediaError::MediaType(_))));

        // Wrong sort prefix is rejected as BadArgs.
        let wrong_sort = match sort {
            MediaSort::Image => MediaSort::Audio,
            MediaSort::Audio => MediaSort::Video,
            MediaSort::Video => MediaSort::Image,
        };
        let mismatched = MediaRef {
            sort: wrong_sort,
            ..base.clone()
        };
        prop_assert!(matches!(mismatched.check(), Err(MediaError::BadArgs(_))));

        // Zero dimensions or half-given dimensions are always rejected.
        for (w, h) in [
            (Some(0), Some(dim)),
            (Some(dim), Some(0)),
            (Some(dim), None),
            (None, Some(dim)),
        ] {
            let bad_dims = MediaRef {
                width: w,
                height: h,
                ..base.clone()
            };
            prop_assert!(matches!(bad_dims.check(), Err(MediaError::BadArgs(_))));
        }

        // Audio rejects dimensions; Image rejects duration_ms.
        let audio_with_dims = MediaRef {
            sort: MediaSort::Audio,
            media_type: format!("audio/{subtype}"),
            width: Some(dim),
            height: Some(dim),
            ..base.clone()
        };
        prop_assert!(matches!(audio_with_dims.check(), Err(MediaError::BadArgs(_))));

        let image_with_dur = MediaRef {
            sort: MediaSort::Image,
            media_type: format!("image/{subtype}"),
            duration_ms: Some(dur),
            ..base
        };
        prop_assert!(matches!(image_with_dur.check(), Err(MediaError::BadArgs(_))));
    }

    #[test]
    fn derived_refcount_counts_only_live_matching_records_and_is_order_invariant(
        target_bytes in prop::collection::vec(any::<u8>(), 1..=64),
        other_bytes in prop::collection::vec(any::<u8>(), 1..=64),
        flags in prop::collection::vec((any::<bool>(), any::<bool>(), any::<u8>()), 0..=40),
    ) {
        prop_assume!(target_bytes != other_bytes);
        let target_ref =
            MediaRef::for_bytes(MediaSort::Image, "image/png", &target_bytes, None, None, None, 0)
                .unwrap();
        let other_ref =
            MediaRef::for_bytes(MediaSort::Image, "image/png", &other_bytes, None, None, None, 0)
                .unwrap();

        let records: Vec<MediaRecord> = flags
            .iter()
            .enumerate()
            .map(|(idx, &(is_target, is_removed, author_byte))| MediaRecord {
                id: Hash::digest(&idx.to_le_bytes()),
                author: [author_byte; 32],
                media: if is_target {
                    target_ref.clone()
                } else {
                    other_ref.clone()
                },
                removal: is_removed
                    .then(|| Hash::digest(&[author_byte, u8::try_from(idx).unwrap()])),
            })
            .collect();

        let expected = flags
            .iter()
            .filter(|&&(is_target, is_removed, _)| is_target && !is_removed)
            .count();
        prop_assert_eq!(derived_refcount(&records, target_ref.content), expected);

        let reversed: Vec<MediaRecord> = records.iter().rev().cloned().collect();
        prop_assert_eq!(derived_refcount(&reversed, target_ref.content), expected);
    }

    #[test]
    fn gc_eligible_enforces_saturating_grace_boundary(
        zero_since in any::<u64>(),
        delta in 0_u64..=GC_GRACE_MS.saturating_mul(2),
    ) {
        let threshold = zero_since.saturating_add(GC_GRACE_MS);
        if threshold > 0 {
            prop_assert!(!gc_eligible(zero_since, threshold - 1));
        }
        prop_assert!(gc_eligible(zero_since, threshold));

        let now = zero_since.saturating_add(delta);
        prop_assert_eq!(gc_eligible(zero_since, now), now >= threshold);
    }

    #[test]
    fn media_stream_enforces_ceiling_credit_non_mutation_and_single_end(
        frames in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=64), 0..=12),
        initial_credit in 0_usize..=4_usize,
        ceiling_a in 1_u64..=256_u64,
        ceiling_b in 1_u64..=512_u64,
        discard_instead in any::<bool>(),
    ) {
        let mut stream = MediaStream::new(
            MediaSort::Video,
            "video/mp4",
            Some(16),
            Some(9),
            Some(1000),
            42,
            initial_credit,
        )
        .with_ceiling(ceiling_a)
        .with_ceiling(ceiling_b);

        // Ceiling only tightens and never exceeds MAX_MEDIA_BYTES.
        let expected_ceiling = ceiling_a.min(ceiling_b).min(MAX_MEDIA_BYTES);
        prop_assert_eq!(stream.ceiling(), expected_ceiling);
        prop_assert!(!stream.is_terminated());
        prop_assert!(stream.end().is_none());

        let mut expected_buf = Vec::new();
        for frame in &frames {
            let before_len = stream.buffered_bytes().len();
            let before_credit = stream.credit();
            let would_total = u64::try_from(before_len + frame.len()).unwrap_or(u64::MAX);

            match stream.push_frame(frame) {
                Ok(()) => {
                    prop_assert!(before_credit > 0);
                    prop_assert!(would_total <= expected_ceiling);
                    prop_assert_eq!(stream.credit(), before_credit - 1);
                    expected_buf.extend_from_slice(frame);
                }
                Err(StreamError::Media(MediaError::Oversize { named, max })) => {
                    prop_assert_eq!(named, would_total);
                    prop_assert_eq!(max, expected_ceiling);
                    prop_assert_eq!(stream.buffered_bytes().len(), before_len);
                    prop_assert_eq!(stream.credit(), before_credit);
                }
                Err(StreamError::Backpressure) => {
                    prop_assert_eq!(before_credit, 0);
                    prop_assert!(would_total <= expected_ceiling);
                    prop_assert_eq!(stream.buffered_bytes().len(), before_len);
                    stream.grant_credit(1);
                    prop_assert_eq!(stream.credit(), 1);
                    prop_assert!(stream.push_frame(frame).is_ok());
                    expected_buf.extend_from_slice(frame);
                }
                Err(other) => {
                    prop_assert!(false, "unexpected stream error: {other}");
                }
            }
        }

        prop_assert_eq!(stream.buffered_bytes(), expected_buf.as_slice());

        // Oversize frame check runs before credit check even when credit == 0.
        let oversized_frame = vec![0_u8; MAX_STREAM_FRAME_BYTES + 1];
        prop_assert_eq!(
            stream.push_frame(&oversized_frame),
            Err(StreamError::FrameTooLarge {
                size: MAX_STREAM_FRAME_BYTES + 1,
                max: MAX_STREAM_FRAME_BYTES,
            })
        );

        if discard_instead {
            prop_assert!(stream.finish_discarded("outside_ceiling").is_ok());
            prop_assert!(stream.is_terminated());
            prop_assert!(stream.buffered_bytes().is_empty());
            prop_assert_eq!(
                stream.end(),
                Some(&StreamEnd::Discarded("outside_ceiling".to_owned()))
            );
            // Disconnect after explicit end is a no-op.
            stream.disconnect();
            prop_assert_eq!(
                stream.end(),
                Some(&StreamEnd::Discarded("outside_ceiling".to_owned()))
            );
        } else {
            let artifact = stream.finish_artifact().unwrap();
            prop_assert!(stream.is_terminated());
            prop_assert!(artifact.verify_content(&expected_buf).is_ok());
            prop_assert_eq!(stream.end(), Some(&StreamEnd::Artifact(artifact)));
            // Disconnect after artifact end does not overwrite the artifact.
            stream.disconnect();
            prop_assert!(matches!(stream.end(), Some(StreamEnd::Artifact(_))));
        }

        // Terminal stream rejects further frames and second end frames.
        prop_assert_eq!(stream.push_frame(b"x"), Err(StreamError::AlreadyEnded));
        prop_assert_eq!(stream.finish_artifact(), Err(StreamError::AlreadyEnded));
        prop_assert_eq!(
            stream.finish_discarded("second"),
            Err(StreamError::AlreadyEnded)
        );
    }
}
