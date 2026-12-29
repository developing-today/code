//! Property-based tests for `id_store::store` (`load_or_create_keypair`
//! idempotence/0600 permission tightening and `open_store(true)` ephemeral
//! blob round-trip).

use id_store::store::{STORE_PATH, StoreType, load_or_create_keypair, open_store};
use proptest::prelude::*;
use tempfile::TempDir;

fn run_async<F: std::future::Future>(fut: F) -> Result<F::Output, TestCaseError> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| TestCaseError::fail(format!("tokio runtime build failed: {e}")))?;
    Ok(rt.block_on(fut))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    /// `load_or_create_keypair` on Unix must create a 32-byte owner-only (0600)
    /// key file, return the identical key on subsequent loads, and tighten
    /// permissive (0644) permissions back to 0600 without altering key bytes.
    #[test]
    fn prop_load_or_create_keypair_idempotent_and_tightens_permissions(
        suffix in "[a-z0-9]{1,12}",
    ) {
        let Ok(dir) = TempDir::new() else {
            return Err(TestCaseError::fail("TempDir::new failed"));
        };
        let key_path = dir.path().join(format!("key-{suffix}.bin"));
        let Some(path_str) = key_path.to_str() else {
            return Err(TestCaseError::fail("non-utf8 temp path"));
        };

        let res = run_async(async {
            let k1 = load_or_create_keypair(path_str).await?;
            let k2 = load_or_create_keypair(path_str).await?;
            Ok::<_, anyhow::Error>((k1, k2))
        })?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            let Ok((k1, k2)) = res else {
                return Err(TestCaseError::fail("load_or_create_keypair failed on Unix"));
            };
            prop_assert_eq!(k1.to_bytes(), k2.to_bytes());
            let Ok(meta) = std::fs::metadata(&key_path) else {
                return Err(TestCaseError::fail("metadata read failed"));
            };
            prop_assert_eq!(meta.len(), 32);
            prop_assert_eq!(meta.permissions().mode() & 0o077, 0);

            // Loosen permissions to 0644 and confirm next load tightens back to 0600.
            let Ok(()) = std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o644)) else {
                return Err(TestCaseError::fail("set_permissions failed"));
            };
            let k3_res = run_async(load_or_create_keypair(path_str))?;
            let Ok(k3) = k3_res else {
                return Err(TestCaseError::fail("reload after chmod failed"));
            };
            prop_assert_eq!(k3.to_bytes(), k1.to_bytes());
            let Ok(meta2) = std::fs::metadata(&key_path) else {
                return Err(TestCaseError::fail("metadata2 read failed"));
            };
            prop_assert_eq!(meta2.permissions().mode() & 0o077, 0);
        }

        #[cfg(not(unix))]
        {
            prop_assert!(res.is_err());
        }
    }

    /// `open_store(true)` must return `StoreType::Ephemeral`, round-trip
    /// arbitrary blob payloads faithfully, and shut down cleanly.
    #[test]
    fn prop_ephemeral_open_store_blob_roundtrip(
        payload in proptest::collection::vec(any::<u8>(), 0..=2048),
    ) {
        let roundtrip = run_async(async {
            let store = open_store(true).await?;
            let is_ephemeral = matches!(store, StoreType::Ephemeral(_));
            let api = store.as_store();
            let added = api.blobs().add_bytes(payload.clone()).await?;
            let fetched = api.blobs().get_bytes(added.hash).await?.to_vec();
            store.shutdown().await?;
            Ok::<_, anyhow::Error>((is_ephemeral, fetched))
        })?;
        let Ok((is_ephemeral, fetched)) = roundtrip else {
            return Err(TestCaseError::fail("ephemeral store round-trip failed"));
        };
        prop_assert!(is_ephemeral);
        prop_assert_eq!(fetched, payload);
        prop_assert_eq!(STORE_PATH, ".iroh-store");
    }
}
