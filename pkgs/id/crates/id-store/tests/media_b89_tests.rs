#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::media::{
    GC_GRACE_MS, MAX_STREAM_FRAME_BYTES, MEDIA_KIND, MEDIA_REMOVAL_KIND, MediaError, MediaRecord,
    MediaRef, MediaSort, MediaStream, StreamEnd, StreamError, derived_refcount, gc_eligible,
    is_media_kind, is_media_removal_kind,
};
use p2panda_core::Hash;

#[test]
fn media_sort_and_ref_content_verification() {
    assert!(is_media_kind(MEDIA_KIND));
    assert!(is_media_removal_kind(MEDIA_REMOVAL_KIND));
    assert_eq!(MediaSort::Image.media_type_prefix(), "image/");
    assert_eq!(MediaSort::Audio.media_type_prefix(), "audio/");
    assert_eq!(MediaSort::Video.media_type_prefix(), "video/");
    assert!(!MediaSort::Image.cap_name().is_empty());

    let bytes = b"fake-png-bytes";
    let mref = MediaRef::for_bytes(
        MediaSort::Image,
        "image/png",
        bytes,
        Some(640),
        Some(480),
        None,
        1_000,
    )
    .unwrap();
    mref.check().unwrap();
    mref.verify_content(bytes).unwrap();
    assert_eq!(
        mref.verify_content(b"other-bytes-xx"),
        Err(MediaError::Hash)
    );
    assert!(matches!(
        mref.verify_content(b"short"),
        Err(MediaError::Size { .. })
    ));
}

#[test]
fn derived_refcount_and_gc_grace_window() {
    let bytes = b"audio-data";
    let mref = MediaRef::for_bytes(
        MediaSort::Audio,
        "audio/ogg",
        bytes,
        None,
        None,
        Some(500),
        1_000,
    )
    .unwrap();
    let rec_live = MediaRecord {
        id: Hash::digest(b"m1"),
        author: [1u8; 32],
        media: mref.clone(),
        removal: None,
    };
    let rec_removed = MediaRecord {
        id: Hash::digest(b"m2"),
        author: [2u8; 32],
        media: mref.clone(),
        removal: Some(Hash::digest(b"rm")),
    };
    assert_eq!(derived_refcount([&rec_live, &rec_removed], mref.content), 1);
    assert!(!gc_eligible(1_000, 1_000 + GC_GRACE_MS - 1));
    assert!(gc_eligible(1_000, 1_000 + GC_GRACE_MS));
}

#[test]
fn media_stream_enforces_credit_frame_size_and_termination() {
    let mut stream = MediaStream::new(
        MediaSort::Audio,
        "audio/mpeg",
        None,
        None,
        Some(100),
        1_000,
        0,
    )
    .with_ceiling(128);
    assert_eq!(stream.ceiling(), 128);
    assert_eq!(stream.credit(), 0);
    assert_eq!(stream.push_frame(b"chunk"), Err(StreamError::Backpressure));

    stream.grant_credit(2);
    assert!(matches!(
        stream.push_frame(&vec![0u8; MAX_STREAM_FRAME_BYTES + 1]),
        Err(StreamError::FrameTooLarge { .. })
    ));
    stream.push_frame(b"hello ").unwrap();
    stream.push_frame(b"audio").unwrap();
    assert_eq!(stream.buffered_bytes(), b"hello audio");

    let artifact = stream.finish_artifact().unwrap();
    artifact.verify_content(b"hello audio").unwrap();
    assert!(stream.is_terminated());
    assert!(matches!(stream.end(), Some(StreamEnd::Artifact(_))));
    assert_eq!(stream.push_frame(b"late"), Err(StreamError::AlreadyEnded));
}
