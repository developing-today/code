#![allow(missing_docs)]

use std::path::PathBuf;

use id_worlds::host::{HOST_FILE_NAME, HostFile, HostLifecycle, LifecycleState, MigrationOut};
use id_worlds::world::hex_encode;
use proptest::prelude::*;
use tempfile::TempDir;

proptest! {
    #[test]
    fn migration_out_json_roundtrip_preserves_all_fields(
        at_secs in any::<u64>(),
        journal_entries in any::<u64>(),
        digest_bytes in any::<[u8; 32]>(),
        source_bytes in any::<[u8; 32]>(),
        filename in "[a-zA-Z0-9._-]{1,40}",
    ) {
        let marker = MigrationOut {
            at_secs,
            journal_entries,
            journal_digest: hex_encode(&digest_bytes),
            source: hex_encode(&source_bytes),
            file: PathBuf::from(filename),
        };
        let encoded = serde_json::to_string(&marker);
        prop_assert!(encoded.is_ok());
        if let Ok(json_str) = encoded {
            let decoded: Result<MigrationOut, _> = serde_json::from_str(&json_str);
            prop_assert_eq!(decoded.ok(), Some(marker));
        }
    }

    #[test]
    fn host_lifecycle_open_preserves_empty_registry_and_valid_lifecycle_states(
        state_idx in 0_usize..3_usize,
    ) {
        let state = LifecycleState::ALL[state_idx];
        let encoded = serde_json::to_string(&state);
        prop_assert!(encoded.is_ok());
        if let Ok(json_str) = encoded {
            let decoded: Result<LifecycleState, _> = serde_json::from_str(&json_str);
            prop_assert_eq!(decoded.ok(), Some(state));
        }

        let dir = TempDir::new();
        prop_assert!(dir.is_ok());
        if let Ok(root) = dir {
            let opened = HostLifecycle::open(root.path());
            prop_assert!(opened.is_ok());
            if let Ok(host) = opened {
                prop_assert!(host.snapshot().worlds.is_empty());
                prop_assert!(HostFile::path_for(root.path()).ends_with(HOST_FILE_NAME));
            }
        }
    }

    #[test]
    fn host_lifecycle_rejects_non_plain_migration_target_ids_without_staging(
        bad_id in prop_oneof![
            Just("".to_owned()),
            Just(".".to_owned()),
            Just("..".to_owned()),
            Just("../escape".to_owned()),
            Just("/abs/path".to_owned()),
            Just("nested/world".to_owned()),
            Just(HOST_FILE_NAME.to_owned()),
            Just(".migration-staging".to_owned()),
            Just("a".repeat(129)),
        ],
        pinned_key in any::<[u8; 32]>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        let dir = TempDir::new();
        prop_assert!(dir.is_ok());
        if let (Ok(runtime), Ok(root)) = (rt, dir) {
            let host = HostLifecycle::open(root.path());
            prop_assert!(host.is_ok());
            if let Ok(host) = host {
                let missing_export = root.path().join("missing.idexport");
                let res = runtime.block_on(host.prepare_migration_candidate(
                    &missing_export,
                    pinned_key,
                    &bad_id,
                ));
                prop_assert!(res.is_err());
                prop_assert!(!root.path().join(".migration-staging").exists());
                prop_assert!(host.snapshot().worlds.is_empty());
            }
        }
    }
}
