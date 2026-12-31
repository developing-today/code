//! Property-based audit tests for `id_store::store` (Pass 5 Batch 10).
//!
//! Covers ephemeral blob streaming, Bao range slicing, and private keypair
//! custody (#3447, #4405):
//! - `StoreType::add_reader_temp`, `blob_size`, and `open_reader` byte-exact round-trips
//! - `export_bao_range_stream` exact byte slicing and empty-range handling (`start >= end`)
//! - `load_or_create_keypair` idempotence and Unix `0600` permission enforcement
//! - `write_private_file` atomic non-clobbering semantics (`AlreadyExists` preserves original)

use std::io::Cursor;

use futures_lite::StreamExt as _;
use proptest::prelude::*;
use tokio::io::AsyncReadExt as _;

use id_store::store::{STORE_PATH, load_or_create_keypair, open_store, write_private_file};

fn err_case(err: impl std::fmt::Display) -> TestCaseError {
    TestCaseError::fail(err.to_string())
}

fn build_rt() -> Result<tokio::runtime::Runtime, TestCaseError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(err_case)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn ephemeral_store_add_reader_temp_size_and_read_roundtrip(
        payload in proptest::collection::vec(any::<u8>(), 0..=2048),
    ) {
        prop_assert_eq!(STORE_PATH, ".iroh-store");
        let rt = build_rt()?;
        rt.block_on(async move {
            let store = open_store(true).await.map_err(err_case)?;
            let expected_len = u64::try_from(payload.len()).map_err(err_case)?;
            let tag = store
                .add_reader_temp(Cursor::new(payload.clone()))
                .await
                .map_err(err_case)?;
            let hash = *tag.hash();

            let size = store.blob_size(hash).await.map_err(err_case)?;
            prop_assert_eq!(size, Some(expected_len));

            let opened = store.open_reader(hash).await.map_err(err_case)?;
            let (reader_len, mut reader) = opened
                .ok_or_else(|| TestCaseError::fail("expected reader for complete blob"))?;
            prop_assert_eq!(reader_len, expected_len);

            let mut actual = Vec::with_capacity(payload.len());
            reader.read_to_end(&mut actual).await.map_err(err_case)?;
            prop_assert_eq!(actual, payload);

            drop(tag);
            store.shutdown().await.map_err(err_case)?;
            Ok(())
        })?;
    }

    #[test]
    fn export_bao_range_stream_exact_slice_and_empty_bounds(
        payload in proptest::collection::vec(any::<u8>(), 1..=2048),
        raw_start in 0_usize..=2048_usize,
        raw_end in 0_usize..=2048_usize,
    ) {
        let rt = build_rt()?;
        rt.block_on(async move {
            let store = open_store(true).await.map_err(err_case)?;
            let tag = store
                .add_reader_temp(Cursor::new(payload.clone()))
                .await
                .map_err(err_case)?;
            let hash = *tag.hash();

            let start = raw_start.min(payload.len());
            let end = raw_end.min(payload.len());
            let start_u64 = u64::try_from(start).map_err(err_case)?;
            let end_u64 = u64::try_from(end).map_err(err_case)?;

            let mut stream = store.export_bao_range_stream(hash, start_u64, end_u64);
            let mut collected = Vec::new();
            while let Some(chunk) = stream.next().await {
                let bytes = chunk.map_err(err_case)?;
                collected.extend_from_slice(&bytes);
            }

            if start >= end {
                prop_assert!(collected.is_empty());
            } else {
                prop_assert_eq!(collected.as_slice(), &payload[start..end]);
            }

            drop(tag);
            store.shutdown().await.map_err(err_case)?;
            Ok(())
        })?;
    }

    #[test]
    fn write_private_file_atomic_non_clobbering_and_exact_bytes(
        first_data in proptest::collection::vec(any::<u8>(), 0..=256),
        second_data in proptest::collection::vec(any::<u8>(), 0..=256),
    ) {
        let rt = build_rt()?;
        rt.block_on(async move {
            let dir = tempfile::tempdir().map_err(err_case)?;
            let file_path = dir.path().join("secret.bin");
            let path_str = file_path
                .to_str()
                .ok_or_else(|| TestCaseError::fail("non-utf8 temp path"))?;

            write_private_file(path_str, &first_data)
                .await
                .map_err(err_case)?;

            // Second write must fail rather than overwrite the first file.
            let second_res = write_private_file(path_str, &second_data).await;
            prop_assert!(second_res.is_err());

            let on_disk = std::fs::read(&file_path).map_err(err_case)?;
            prop_assert_eq!(on_disk, first_data);

            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                let mode = std::fs::metadata(&file_path)
                    .map_err(err_case)?
                    .permissions()
                    .mode()
                    & 0o777;
                prop_assert_eq!(mode, 0o600);
            }
            Ok(())
        })?;
    }

    #[test]
    fn load_or_create_keypair_is_idempotent_and_owner_only(
        suffix in "[a-z0-9]{1,12}",
    ) {
        let rt = build_rt()?;
        rt.block_on(async move {
            let dir = tempfile::tempdir().map_err(err_case)?;
            let key_path = dir.path().join(format!("node-{suffix}.key"));
            let path_str = key_path
                .to_str()
                .ok_or_else(|| TestCaseError::fail("non-utf8 temp path"))?;

            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                let created = load_or_create_keypair(path_str).await.map_err(err_case)?;
                let reloaded = load_or_create_keypair(path_str).await.map_err(err_case)?;
                prop_assert_eq!(created.to_bytes(), reloaded.to_bytes());
                prop_assert_eq!(created.public(), reloaded.public());

                let mode = std::fs::metadata(&key_path)
                    .map_err(err_case)?
                    .permissions()
                    .mode()
                    & 0o777;
                prop_assert_eq!(mode, 0o600);
            }
            Ok(())
        })?;
    }
}
