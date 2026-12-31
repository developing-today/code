//! Property-based audit tests for `id_store::store` keypair custody and blob storage invariants.
//!
//! Producer batch: `id-store-audit-store-20261231-185249-v1`
//! Model: `Gemini` (runtime exposes only the generic name `Gemini`)
//! Timestamp: `2026-12-31T18:52:49Z` (`2026-12-31T12:52:49-06:00`)

use std::io::Cursor;
use std::time::Duration;

use futures_lite::StreamExt as _;
use id_store::store::{
    STORE_PATH, StoreType, add_reader_persistent, open_blob_reader, open_store,
    open_store_with_gc,
};
use iroh_blobs::{Hash, api::blobs::ImportMode, store::GcConfig};
use proptest::prelude::*;
use tempfile::TempDir;
use tokio::io::AsyncReadExt as _;

#[cfg(unix)]
use id_store::store::{load_or_create_keypair, write_private_file};

fn block_on<F, T>(fut: F) -> Result<T, TestCaseError>
where
    F: std::future::Future<Output = Result<T, TestCaseError>>,
{
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| TestCaseError::fail(format!("failed to build tokio runtime: {err}")))?;
    rt.block_on(fut)
}

fn arb_filename() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,15}"
}

fn arb_payload() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..=24_576)
}

fn arb_non_empty_payload() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=8_192)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[cfg(unix)]
    #[test]
    fn prop_write_private_file_and_load_keypair_roundtrip(
        key_bytes in any::<[u8; 32]>(),
        name in arb_filename(),
        overwrite_bytes in any::<[u8; 32]>(),
    ) {
        use std::os::unix::fs::PermissionsExt as _;

        block_on(async move {
            let dir = TempDir::new()
                .map_err(|err| TestCaseError::fail(format!("TempDir::new failed: {err}")))?;
            let key_path = dir.path().join(name);
            let Some(key_path_str) = key_path.to_str() else {
                return Err(TestCaseError::fail("temp key path is not valid UTF-8"));
            };

            write_private_file(key_path_str, &key_bytes)
                .await
                .map_err(|err| TestCaseError::fail(format!("write_private_file failed: {err}")))?;

            let mode = std::fs::metadata(&key_path)
                .map_err(|err| TestCaseError::fail(format!("metadata failed: {err}")))?
                .permissions()
                .mode()
                & 0o777;
            prop_assert_eq!(mode, 0o600);

            // First-writer-wins: a second write_private_file must never overwrite the existing key.
            let second_write = write_private_file(key_path_str, &overwrite_bytes).await;
            prop_assert!(second_write.is_err());

            let loaded = load_or_create_keypair(key_path_str)
                .await
                .map_err(|err| TestCaseError::fail(format!("load_or_create_keypair failed: {err}")))?;
            prop_assert_eq!(loaded.to_bytes(), key_bytes);

            // Reloading is idempotent.
            let reloaded = load_or_create_keypair(key_path_str)
                .await
                .map_err(|err| TestCaseError::fail(format!("second load failed: {err}")))?;
            prop_assert_eq!(reloaded.to_bytes(), key_bytes);
            prop_assert_eq!(reloaded.public(), loaded.public());

            Ok(())
        })?;
    }

    #[cfg(unix)]
    #[test]
    fn prop_load_or_create_keypair_tightens_loose_permissions(
        key_bytes in any::<[u8; 32]>(),
        name in arb_filename(),
        loose_bits in prop::sample::select(vec![0o644u32, 0o640u32, 0o660u32, 0o666u32]),
    ) {
        use std::os::unix::fs::PermissionsExt as _;

        block_on(async move {
            let dir = TempDir::new()
                .map_err(|err| TestCaseError::fail(format!("TempDir::new failed: {err}")))?;
            let key_path = dir.path().join(name);
            let Some(key_path_str) = key_path.to_str() else {
                return Err(TestCaseError::fail("temp key path is not valid UTF-8"));
            };

            std::fs::write(&key_path, key_bytes)
                .map_err(|err| TestCaseError::fail(format!("std::fs::write failed: {err}")))?;
            std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(loose_bits))
                .map_err(|err| TestCaseError::fail(format!("set_permissions failed: {err}")))?;

            let loaded = load_or_create_keypair(key_path_str)
                .await
                .map_err(|err| TestCaseError::fail(format!("load_or_create_keypair failed: {err}")))?;
            prop_assert_eq!(loaded.to_bytes(), key_bytes);

            let mode = std::fs::metadata(&key_path)
                .map_err(|err| TestCaseError::fail(format!("metadata failed: {err}")))?
                .permissions()
                .mode()
                & 0o777;
            prop_assert_eq!(mode, 0o600);

            Ok(())
        })?;
    }

    #[test]
    fn prop_ephemeral_store_reader_and_bao_range_matches_slice(
        payload in arb_payload(),
        raw_a in any::<usize>(),
        raw_b in any::<usize>(),
    ) {
        prop_assert_eq!(STORE_PATH, ".iroh-store");

        block_on(async move {
            let store = open_store(true)
                .await
                .map_err(|err| TestCaseError::fail(format!("open_store failed: {err}")))?;
            prop_assert!(matches!(store, StoreType::Ephemeral(_)));

            let expected_hash = Hash::new(&payload);
            let expected_len = u64::try_from(payload.len())
                .map_err(|err| TestCaseError::fail(format!("len try_from failed: {err}")))?;

            let tag = store
                .add_reader_temp(Cursor::new(payload.clone()))
                .await
                .map_err(|err| TestCaseError::fail(format!("add_reader_temp failed: {err}")))?;
            prop_assert_eq!(tag.hash(), expected_hash);

            let size = store
                .blob_size(expected_hash)
                .await
                .map_err(|err| TestCaseError::fail(format!("blob_size failed: {err}")))?;
            prop_assert_eq!(size, Some(expected_len));

            let opened = store
                .open_reader(expected_hash)
                .await
                .map_err(|err| TestCaseError::fail(format!("open_reader failed: {err}")))?;
            let Some((reader_size, mut reader)) = opened else {
                return Err(TestCaseError::fail("expected Some reader for stored blob"));
            };
            prop_assert_eq!(reader_size, expected_len);

            let mut read_back = Vec::new();
            reader
                .read_to_end(&mut read_back)
                .await
                .map_err(|err| TestCaseError::fail(format!("read_to_end failed: {err}")))?;
            prop_assert_eq!(&read_back, &payload);

            // Valid Bao range slice matches exact subslice.
            let len_plus_one = payload.len().saturating_add(1);
            let bound_a = raw_a % len_plus_one;
            let bound_b = raw_b % len_plus_one;
            let (start_usize, end_usize) = if bound_a <= bound_b {
                (bound_a, bound_b)
            } else {
                (bound_b, bound_a)
            };
            let start_u64 = u64::try_from(start_usize)
                .map_err(|err| TestCaseError::fail(format!("start try_from failed: {err}")))?;
            let end_u64 = u64::try_from(end_usize)
                .map_err(|err| TestCaseError::fail(format!("end try_from failed: {err}")))?;

            let mut stream = store.export_bao_range_stream(expected_hash, start_u64, end_u64);
            let mut sliced = Vec::new();
            while let Some(item) = stream.next().await {
                let chunk = item
                    .map_err(|err| TestCaseError::fail(format!("bao range stream error: {err}")))?;
                sliced.extend_from_slice(&chunk);
            }
            prop_assert_eq!(sliced.as_slice(), &payload[start_usize..end_usize]);

            // Inverted range (start > end) always yields an empty stream.
            if end_u64 > start_u64 {
                let mut inverted = store.export_bao_range_stream(expected_hash, end_u64, start_u64);
                prop_assert!(inverted.next().await.is_none());
            }

            drop(tag);
            store
                .shutdown()
                .await
                .map_err(|err| TestCaseError::fail(format!("shutdown failed: {err}")))?;
            Ok(())
        })?;
    }

    #[test]
    fn prop_add_path_temp_and_persistent_reader_share_content_hash(
        payload in arb_non_empty_payload(),
        name in arb_filename(),
    ) {
        block_on(async move {
            let dir = TempDir::new()
                .map_err(|err| TestCaseError::fail(format!("TempDir::new failed: {err}")))?;
            let file_path = dir.path().join(name);
            std::fs::write(&file_path, &payload)
                .map_err(|err| TestCaseError::fail(format!("std::fs::write failed: {err}")))?;

            let gc = GcConfig {
                interval: Duration::from_secs(5),
                add_protected: None,
            };
            let store = open_store_with_gc(true, Some(gc))
                .await
                .map_err(|err| TestCaseError::fail(format!("open_store_with_gc failed: {err}")))?;
            prop_assert!(matches!(store, StoreType::Ephemeral(_)));

            let path_tag = store
                .add_path_temp(&file_path, ImportMode::Copy)
                .await
                .map_err(|err| TestCaseError::fail(format!("add_path_temp failed: {err}")))?;
            let api = store.as_store();
            let reader_hash = add_reader_persistent(api.blobs(), Cursor::new(payload.clone()))
                .await
                .map_err(|err| TestCaseError::fail(format!("add_reader_persistent failed: {err}")))?;

            let expected_hash = Hash::new(&payload);
            prop_assert_eq!(path_tag.hash(), expected_hash);
            prop_assert_eq!(reader_hash, expected_hash);

            let opened = open_blob_reader(api.blobs(), reader_hash)
                .await
                .map_err(|err| TestCaseError::fail(format!("open_blob_reader failed: {err}")))?;
            let Some((size, mut reader)) = opened else {
                return Err(TestCaseError::fail("expected Some reader after persistent add"));
            };
            let expected_len = u64::try_from(payload.len())
                .map_err(|err| TestCaseError::fail(format!("len try_from failed: {err}")))?;
            prop_assert_eq!(size, expected_len);

            let mut buf = Vec::new();
            reader
                .read_to_end(&mut buf)
                .await
                .map_err(|err| TestCaseError::fail(format!("read_to_end failed: {err}")))?;
            prop_assert_eq!(buf, payload);

            drop(path_tag);
            store
                .shutdown()
                .await
                .map_err(|err| TestCaseError::fail(format!("shutdown failed: {err}")))?;
            Ok(())
        })?;
    }

    #[test]
    fn prop_missing_hash_returns_none_for_size_and_reader(raw_hash in any::<[u8; 32]>()) {
        block_on(async move {
            let store = open_store(true)
                .await
                .map_err(|err| TestCaseError::fail(format!("open_store failed: {err}")))?;
            let missing = Hash::from_bytes(raw_hash);

            let size = store
                .blob_size(missing)
                .await
                .map_err(|err| TestCaseError::fail(format!("blob_size failed: {err}")))?;
            prop_assert_eq!(size, None);

            let reader = store
                .open_reader(missing)
                .await
                .map_err(|err| TestCaseError::fail(format!("open_reader failed: {err}")))?;
            prop_assert!(reader.is_none());

            store
                .shutdown()
                .await
                .map_err(|err| TestCaseError::fail(format!("shutdown failed: {err}")))?;
            Ok(())
        })?;
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2))]

    #[cfg(unix)]
    #[test]
    fn prop_load_or_create_keypair_rejects_non_32_byte_files(
        bad_bytes in prop::collection::vec(any::<u8>(), 0..=64)
            .prop_filter("key length must not be 32", |bytes| bytes.len() != 32),
        name in arb_filename(),
    ) {
        block_on(async move {
            let dir = TempDir::new()
                .map_err(|err| TestCaseError::fail(format!("TempDir::new failed: {err}")))?;
            let key_path = dir.path().join(name);
            let Some(key_path_str) = key_path.to_str() else {
                return Err(TestCaseError::fail("temp key path is not valid UTF-8"));
            };

            std::fs::write(&key_path, &bad_bytes)
                .map_err(|err| TestCaseError::fail(format!("std::fs::write failed: {err}")))?;

            let res = load_or_create_keypair(key_path_str).await;
            prop_assert!(res.is_err());

            // Rejecting a corrupt key must not overwrite or truncate the file.
            let preserved = std::fs::read(&key_path)
                .map_err(|err| TestCaseError::fail(format!("std::fs::read failed: {err}")))?;
            prop_assert_eq!(preserved, bad_bytes);
            Ok(())
        })?;
    }
}
