#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::bridge::{
    BridgeLimits, TAG_CHALLENGE, TAG_ERROR, TAG_PULL, TAG_PUSH, encode_batch, summarize_outcomes,
};

#[test]
fn bridge_tags_limits_and_batch_encoding() {
    let tags = [TAG_CHALLENGE, TAG_PULL, TAG_PUSH, TAG_ERROR];
    for i in 0..tags.len() {
        for j in (i + 1)..tags.len() {
            assert_ne!(tags[i], tags[j]);
        }
    }

    let limits = BridgeLimits::default();
    assert!(limits.max_batch_items > 0);
    assert!(limits.max_frame_bytes > 0);

    let encoded = encode_batch(&[b"alpha".to_vec(), b"beta".to_vec()]);
    assert!(!encoded.is_empty());

    let summary = summarize_outcomes(&[]);
    assert_eq!(summary.accepted, 0);
    assert_eq!(summary.duplicate, 0);
    assert_eq!(summary.rejected, 0);
}
