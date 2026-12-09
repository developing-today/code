#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::frames::{MAX_FRAME_BYTES, read_frame_from};
use tokio::io::AsyncWriteExt as _;

#[tokio::test]
async fn truncated_header_and_truncated_body_fail() {
    let (mut w, mut r) = tokio::io::duplex(64);
    w.write_all(&[0, 0, 1]).await.unwrap();
    drop(w);
    assert!(read_frame_from(&mut r).await.is_err());

    let (mut w, mut r) = tokio::io::duplex(64);
    w.write_all(&10u32.to_be_bytes()).await.unwrap();
    w.write_all(b"short").await.unwrap();
    drop(w);
    assert!(read_frame_from(&mut r).await.is_err());
}

#[tokio::test]
async fn oversized_declared_length_fails_immediately() {
    let (mut w, mut r) = tokio::io::duplex(64);
    let over = u32::try_from(MAX_FRAME_BYTES + 1).unwrap().to_be_bytes();
    w.write_all(&over).await.unwrap();
    assert!(read_frame_from(&mut r).await.is_err());
}
