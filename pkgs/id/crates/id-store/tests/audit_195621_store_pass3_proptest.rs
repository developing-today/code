//! Pass-3 property-based audit tests for `id_store::store` (Refs #4405).
//!
//! Validates:
//! - Ephemeral store blob round-trips (`add_reader_persistent`, `blob_size`,
//!   `open_reader`) and `export_bao_range_stream` exact byte-range slicing
//!   across multi-chunk payloads as well as degenerate `start >= end_exclusive`
//!   empty ranges.
//! - Persistent `open_store_at` durability across clean shutdown and reopen
//!   for arbitrary blobs and tag mappings.
//! - `load_or_create_keypair` idempotency, owner-only `0o600` key custody on
//!   Unix, and `write_private_file` exact byte persistence.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use futures_lite::StreamExt as _;
use id_store::store::{
    StoreType, add_reader_persistent, load_or_create_keypair, open_store, open_store_at,
    write_private_file,
};
use proptest::prelude::*;
use tempfile::TempDir;
use tokio::io::AsyncReadExt as _;

fn tag_name_strategy() -> BoxedStrategy<String> {
    proptest::string::string_regex("[a-z0-9][a-z0-9._-]{0,20}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("tag-0".to_owned()).boxed())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Arbitrary payloads added to an ephemeral store must report exact
    /// `blob_size`, read back identically via `open_reader`, and slice
    /// byte-for-byte via `export_bao_range_stream` across chunk boundaries,
    /// while degenerate ranges (`start >= end_exclusive`) yield an empty stream.
    #[test]
    fn prop_ephemeral_blob_roundtrip_size_and_bao_range_slicing(
        payload in prop::collection::vec(any::<u8>(), 1..=20_480),
        raw_a in 0usize..=20_480,
        raw_b in 0usize..=20_480,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let store_type = open_store(true).await.unwrap();
            assert!(matches!(store_type, StoreType::Ephemeral(_)));

            let hash = add_reader_persistent(
                store_type.as_store().blobs(),
                std::io::Cursor::new(payload.clone()),
            )
            .await
            .unwrap();

            let reported = store_type.blob_size(hash).await.unwrap();
            assert_eq!(reported, Some(payload.len() as u64));

            let (reader_len, mut reader) = store_type.open_reader(hash).await.unwrap().unwrap();
            assert_eq!(reader_len, payload.len() as u64);
            let mut full_read = Vec::with_capacity(payload.len());
            reader.read_to_end(&mut full_read).await.unwrap();
            assert_eq!(full_read, payload);

            let len = payload.len();
            let lo = raw_a.min(raw_b) % len;
            let hi = (raw_a.max(raw_b) % len).max(lo + 1).min(len);

            let mut stream = store_type.export_bao_range_stream(hash, lo as u64, hi as u64);
            let mut sliced = Vec::new();
            while let Some(chunk) = stream.next().await {
                sliced.extend_from_slice(&chunk.unwrap());
            }
            assert_eq!(sliced.as_slice(), &payload[lo..hi]);

            // Degenerate range (start >= end_exclusive) must immediately yield empty.
            let mut empty_stream = store_type.export_bao_range_stream(hash, hi as u64, lo as u64);
            assert!(empty_stream.next().await.is_none());

            store_type.shutdown().await.unwrap();
        });
    }

    /// Persistent stores opened via `open_store_at` must survive a clean
    /// `shutdown()` and subsequent reopen with exact blob bytes and tag links.
    #[test]
    fn prop_open_store_at_persistence_and_reopen_roundtrip(
        tag in tag_name_strategy(),
        payload in prop::collection::vec(any::<u8>(), 0..=4096),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = TempDir::new().unwrap();
            let store_path = dir.path().join("persistent-store");

            let saved_hash = {
                let store_type = open_store_at(&store_path).await.unwrap();
                assert!(matches!(store_type, StoreType::Persistent(_)));
                let store = store_type.as_store();
                let res = store.blobs().add_bytes(payload.clone()).await.unwrap();
                store.tags().set(tag.as_bytes(), res.hash).await.unwrap();
                store_type.shutdown().await.unwrap();
                res.hash
            };

            let reopened = open_store_at(&store_path).await.unwrap();
            let store = reopened.as_store();
            let tag_info = store.tags().get(tag.as_bytes()).await.unwrap().unwrap();
            assert_eq!(tag_info.hash, saved_hash);

            let bytes = store.blobs().get_bytes(saved_hash).await.unwrap();
            assert_eq!(bytes.as_ref(), payload.as_slice());

            reopened.shutdown().await.unwrap();
        });
    }

    /// `load_or_create_keypair` must be idempotent across reloads (preserving
    /// exact public key identity and owner-only 0o600 permissions on Unix),
    /// and `write_private_file` must persist arbitrary byte slices verbatim.
    #[test]
    fn prop_write_private_file_and_keypair_custody_idempotency(
        stem in tag_name_strategy(),
        secret_bytes in prop::collection::vec(any::<u8>(), 0..=1024),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = TempDir::new().unwrap();
            let key_path = dir.path().join(format!("{stem}.key"));
            let key_path_str = key_path.to_str().unwrap();

            let first = load_or_create_keypair(key_path_str).await.unwrap();
            let second = load_or_create_keypair(key_path_str).await.unwrap();
            assert_eq!(first.public(), second.public());
            assert_eq!(first.to_bytes(), second.to_bytes());

            let priv_path = dir.path().join(format!("{stem}.priv"));
            let priv_path_str = priv_path.to_str().unwrap();
            write_private_file(priv_path_str, &secret_bytes).await.unwrap();
            assert_eq!(std::fs::read(&priv_path).unwrap(), secret_bytes);

            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                let key_mode = std::fs::metadata(&key_path).unwrap().permissions().mode() & 0o777;
                let priv_mode = std::fs::metadata(&priv_path).unwrap().permissions().mode() & 0o777;
                assert_eq!(key_mode, 0o600);
                assert_eq!(priv_mode, 0o600);
            }
        });
    }
}
