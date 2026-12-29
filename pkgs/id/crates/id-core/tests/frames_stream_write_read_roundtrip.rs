//! ABI drift audit (2026-12-28T22:19:01Z, base e05b7143e314): pure Rust
//! async integration test suite exercising pkgs/id/crates/id-core/src/frames.rs
//! with zero FFI symbols, host shims, or Roc platform bindings; no drift against
//! pkgs/id/examples/roc-world/ABI.md, pkgs/id/examples/roc-web-wasm/ABI.md, or
//! pkgs/id/examples/roc-stdio/platform.roc. (Refs #20792, Refs #20785)
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::frames::{mark_binary_frame, read_frame_from, unmark_binary_frame, write_frame_to};

#[tokio::test]
async fn stream_roundtrips_text_empty_and_binary_frames_then_eof() {
    let (mut writer, mut reader) = tokio::io::duplex(256);
    let bin = mark_binary_frame(&[1, 2, 3, 4]);
    let bin_expected = bin.clone();

    let send_task = tokio::spawn(async move {
        write_frame_to(&mut writer, br#"{"ok":true}"#)
            .await
            .unwrap();
        write_frame_to(&mut writer, b"").await.unwrap();
        write_frame_to(&mut writer, &bin).await.unwrap();
    });

    assert_eq!(
        read_frame_from(&mut reader).await.unwrap(),
        Some(br#"{"ok":true}"#.to_vec())
    );
    assert_eq!(
        read_frame_from(&mut reader).await.unwrap(),
        Some(Vec::new())
    );
    let got_bin = read_frame_from(&mut reader).await.unwrap().unwrap();
    assert_eq!(got_bin, bin_expected);
    assert_eq!(unmark_binary_frame(&got_bin), Some(&[1, 2, 3, 4][..]));

    send_task.await.unwrap();
    assert_eq!(read_frame_from(&mut reader).await.unwrap(), None);
}
