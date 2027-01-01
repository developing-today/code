//! Pass-4 property-based audit tests for `id_store::store` (run 175801).
//!
//! Validates:
//! - Content-addressed equivalence between `add_reader_temp` and
//!   `add_reader_persistent`, exact `blob_size` / `open_reader` round-trips
//!   (including empty payloads), and `Ok(None)` for absent blob hashes.
//! - `export_bao_range_stream` exact byte-slice fidelity across multi-chunk
//!   16 KiB Bao boundaries, full-range `(0, u64::MAX)` streaming, and empty
//!   output for degenerate `start >= end_exclusive` bounds.
//! - `StoreType::add_path_temp` file import and `open_store_at` persistence
//!   across clean shutdown and reopen.
//! - `write_private_file` non-overwriting atomic publication and Unix `0o600`
//!   permissions, plus `load_or_create_keypair` idempotence and permission
//!   tightening from `0o644` to `0o600`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use futures_lite::StreamExt as _;
use id_store::store::{
    StoreType, add_reader_persistent, add_reader_temp, load_or_create_keypair, open_store,
    open_store_at, write_private_file,
};
use iroh_blobs::Hash;
use iroh_blobs::api::blobs::ImportMode;
use proptest::prelude::*;
use tempfile::TempDir;
use tokio::io::AsyncReadExt as _;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// `add_reader_temp` and `add_reader_persistent` must produce identical
    /// content-addressed hashes, exact `blob_size`, and exact `open_reader`
    /// byte output, while an absent random hash reports `Ok(None)`.
    #[test]
    fn prop_reader_temp_vs_persistent_equivalence_and_missing_hash(
        payload in prop::collection::vec(any::<u8>(), 0..=8192),
        missing_seed in any::<[u8; 32]>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let store_type = open_store(true).await.unwrap();
            assert!(matches!(store_type, StoreType::Ephemeral(_)));
            let api = store_type.as_store();

            let temp_tag = add_reader_temp(
                api.blobs(),
                std::io::Cursor::new(payload.clone()),
            )
            .await
            .unwrap();
            let temp_hash = temp_tag.hash();

            let persistent_hash = add_reader_persistent(
                api.blobs(),
                std::io::Cursor::new(payload.clone()),
            )
            .await
            .unwrap();
            assert_eq!(temp_hash, persistent_hash);

            let size = store_type.blob_size(persistent_hash).await.unwrap();
            assert_eq!(size, Some(payload.len() as u64));

            let (reader_size, mut reader) = store_type
                .open_reader(persistent_hash)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(reader_size, payload.len() as u64);
            let mut out = Vec::with_capacity(payload.len());
            reader.read_to_end(&mut out).await.unwrap();
            assert_eq!(out, payload);

            let missing = Hash::from_bytes(missing_seed);
            if missing != persistent_hash {
                assert_eq!(store_type.blob_size(missing).await.unwrap(), None);
                assert!(store_type.open_reader(missing).await.unwrap().is_none());
            }

            drop(temp_tag);
            store_type.shutdown().await.unwrap();
        });
    }

    /// `export_bao_range_stream` must return exact byte slices across 16 KiB
    /// Bao chunk-group boundaries, match the entire blob for `(0, u64::MAX)`,
    /// and return an empty stream when `start >= end_exclusive`.
    #[test]
    fn prop_bao_range_stream_multichunk_full_and_degenerate(
        payload in prop::collection::vec(any::<u8>(), 1..=36_864),
        raw_a in 0usize..=36_864,
        raw_b in 0usize..=36_864,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let store_type = open_store(true).await.unwrap();
            let hash = add_reader_persistent(
                store_type.as_store().blobs(),
                std::io::Cursor::new(payload.clone()),
            )
            .await
            .unwrap();

            let len = payload.len();
            let lo = raw_a.min(raw_b) % len;
            let hi = (raw_a.max(raw_b) % len).max(lo + 1).min(len);

            let mut slice_stream = store_type.export_bao_range_stream(hash, lo as u64, hi as u64);
            let mut slice_bytes = Vec::with_capacity(hi - lo);
            while let Some(chunk) = slice_stream.next().await {
                slice_bytes.extend_from_slice(&chunk.unwrap());
            }
            assert_eq!(slice_bytes, payload[lo..hi]);

            // Full-range sentinel (0, u64::MAX) streams the entire payload.
            let mut full_stream = store_type.export_bao_range_stream(hash, 0, u64::MAX);
            let mut full_bytes = Vec::with_capacity(len);
            while let Some(chunk) = full_stream.next().await {
                full_bytes.extend_from_slice(&chunk.unwrap());
            }
            assert_eq!(full_bytes, payload);

            // Degenerate bounds (start == end and start > end) yield empty streams.
            let mut eq_stream = store_type.export_bao_range_stream(hash, lo as u64, lo as u64);
            assert!(eq_stream.next().await.is_none());

            let mut rev_stream = store_type.export_bao_range_stream(hash, hi as u64, lo as u64);
            assert!(rev_stream.next().await.is_none());

            store_type.shutdown().await.unwrap();
        });
    }

    /// Importing a file via `StoreType::add_path_temp` into a persistent
    /// `open_store_at` store and tagging it must persist intact across
    /// shutdown and reopen.
    #[test]
    fn prop_add_path_temp_and_persistent_reopen(
        payload in prop::collection::vec(any::<u8>(), 1..=8192),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = TempDir::new().unwrap();
            let src_file = dir.path().join("input.bin");
            std::fs::write(&src_file, &payload).unwrap();
            let store_dir = dir.path().join("store");

            let store_type = open_store_at(&store_dir).await.unwrap();
            assert!(matches!(store_type, StoreType::Persistent(_)));

            let temp_tag = store_type
                .add_path_temp(&src_file, ImportMode::Copy)
                .await
                .unwrap();
            let hash = temp_tag.hash();
            store_type
                .as_store()
                .tags()
                .set("audit-175801", hash)
                .await
                .unwrap();
            drop(temp_tag);
            store_type.shutdown().await.unwrap();

            let reopened = open_store_at(&store_dir).await.unwrap();
            assert_eq!(reopened.blob_size(hash).await.unwrap(), Some(payload.len() as u64));
            let (_, mut reader) = reopened.open_reader(hash).await.unwrap().unwrap();
            let mut restored = Vec::with_capacity(payload.len());
            reader.read_to_end(&mut restored).await.unwrap();
            assert_eq!(restored, payload);
            reopened.shutdown().await.unwrap();
        });
    }

    /// `write_private_file` must publish exact bytes atomically without
    /// overwriting an existing file, and `load_or_create_keypair` must remain
    /// idempotent while tightening overly broad Unix permissions to `0o600`.
    #[test]
    fn prop_private_file_no_overwrite_and_keypair_custody(
        first_bytes in prop::collection::vec(any::<u8>(), 1..=128),
        second_bytes in prop::collection::vec(any::<u8>(), 1..=128),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = TempDir::new().unwrap();
            let secret_path = dir.path().join("secret.bin");
            let secret_str = secret_path.to_str().unwrap();

            write_private_file(secret_str, &first_bytes).await.unwrap();
            assert_eq!(std::fs::read(&secret_path).unwrap(), first_bytes);

            // Second write must fail with AlreadyExists and preserve original bytes.
            let second_err = write_private_file(secret_str, &second_bytes)
                .await
                .unwrap_err();
            let io_err = second_err.downcast_ref::<std::io::Error>();
            assert!(
                io_err.is_some_and(|e| e.kind() == std::io::ErrorKind::AlreadyExists),
                "expected AlreadyExists, got: {second_err}"
            );
            assert_eq!(std::fs::read(&secret_path).unwrap(), first_bytes);

            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;

                let mode = std::fs::metadata(&secret_path).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o600);

                let key_path = dir.path().join("node.key");
                let key_str = key_path.to_str().unwrap();
                let k1 = load_or_create_keypair(key_str).await.unwrap();
                let k2 = load_or_create_keypair(key_str).await.unwrap();
                assert_eq!(k1.public(), k2.public());

                // Widen permissions to 0o644 and confirm load_or_create_keypair tightens to 0o600.
                std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o644))
                    .unwrap();
                let k3 = load_or_create_keypair(key_str).await.unwrap();
                assert_eq!(k1.public(), k3.public());
                let tightened =
                    std::fs::metadata(&key_path).unwrap().permissions().mode() & 0o777;
                assert_eq!(tightened, 0o600);
            }
        });
    }
}
