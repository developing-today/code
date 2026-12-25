#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::media::{
    GC_GRACE_MS, MAX_MEDIA_BYTES, MAX_STREAM_FRAME_BYTES, MEDIA_KIND, MEDIA_REMOVAL_KIND,
    MediaError, MediaRef, MediaSort, gc_eligible, is_media_kind, is_media_removal_kind,
};

#[test]
fn media_constants_and_sort_metadata() {
    assert_eq!(MEDIA_KIND, "media.put");
    assert_eq!(MEDIA_REMOVAL_KIND, "media.remove");
    assert_eq!(MAX_MEDIA_BYTES, 256 * 1024 * 1024);
    assert_eq!(MAX_STREAM_FRAME_BYTES, 64 * 1024);
    assert!(is_media_kind(MEDIA_KIND));
    assert!(!is_media_kind(MEDIA_REMOVAL_KIND));
    assert!(is_media_removal_kind(MEDIA_REMOVAL_KIND));

    assert_eq!(MediaSort::Image.cap_name(), "media.image");
    assert_eq!(MediaSort::Image.media_type_prefix(), "image/");
    assert_eq!(MediaSort::Audio.cap_name(), "media.audio");
    assert_eq!(MediaSort::Audio.media_type_prefix(), "audio/");
    assert_eq!(MediaSort::Video.cap_name(), "media.video");
    assert_eq!(MediaSort::Video.media_type_prefix(), "video/");
}

#[test]
fn media_ref_validation_and_gc_grace_window() {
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
    assert!(mref.check().is_ok());
    assert!(mref.verify_content(bytes).is_ok());
    assert_eq!(
        mref.verify_content(b"other-png-byte"),
        Err(MediaError::Hash)
    );

    assert!(matches!(
        MediaRef::for_bytes(
            MediaSort::Audio,
            "image/png",
            bytes,
            None,
            None,
            Some(100),
            1
        ),
        Err(MediaError::BadArgs(_))
    ));

    assert!(!gc_eligible(1_000, 1_000 + GC_GRACE_MS - 1));
    assert!(gc_eligible(1_000, 1_000 + GC_GRACE_MS));
}
