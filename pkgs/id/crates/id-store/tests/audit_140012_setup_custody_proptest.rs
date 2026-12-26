//! Property-based round-trip, no-overwrite, length-validation, permission-
//! tightening, and idempotent-destroy tests for `id_store::setup_custody::FileKeyCustody`
//! (Refs #5884, #20411, #4405, #20785).

#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::os::unix::fs::PermissionsExt as _;

use ed25519_dalek::SigningKey;
use id_core::setup_ceremony::KeyCustody;
use id_store::setup_custody::FileKeyCustody;
use proptest::prelude::*;
use tempfile::tempdir;

fn file_mode(path: &std::path::Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn permissive_mode_strategy() -> impl Strategy<Value = u32> {
    prop_oneof![
        Just(0o644),
        Just(0o640),
        Just(0o604),
        Just(0o666),
        Just(0o620),
        Just(0o664),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn create_load_round_trip_enforces_0600_and_leaves_no_temp_files(
        seed in any::<[u8; 32]>(),
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("native-key");
        let mut custody = FileKeyCustody::new(&path);
        prop_assert_eq!(custody.path(), path.as_path());
        prop_assert!(custody.load().unwrap().is_none());

        let key = SigningKey::from_bytes(&seed);
        custody.create(&key).unwrap();
        prop_assert_eq!(file_mode(custody.path()), 0o600);
        let on_disk = std::fs::read(custody.path()).unwrap();
        prop_assert_eq!(on_disk.as_slice(), seed.as_slice());

        let loaded = custody.load().unwrap().unwrap();
        prop_assert_eq!(loaded.to_bytes(), seed);
        prop_assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn create_never_overwrites_existing_key(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
    ) {
        let dir = tempdir().unwrap();
        let mut custody = FileKeyCustody::new(dir.path().join("native-key"));
        let first = SigningKey::from_bytes(&seed_a);
        let second = SigningKey::from_bytes(&seed_b);

        custody.create(&first).unwrap();
        let err = custody.create(&second).unwrap_err();
        prop_assert!(err.0.contains("already exists"));
        prop_assert_eq!(custody.load().unwrap().unwrap().to_bytes(), seed_a);
    }

    #[test]
    fn load_rejects_any_non_32_byte_file(
        bytes in proptest::collection::vec(any::<u8>(), 0..=128)
            .prop_filter("must not be 32 bytes", |b| b.len() != 32),
    ) {
        let dir = tempdir().unwrap();
        let custody = FileKeyCustody::new(dir.path().join("native-key"));
        std::fs::write(custody.path(), &bytes).unwrap();
        std::fs::set_permissions(custody.path(), std::fs::Permissions::from_mode(0o600)).unwrap();

        let err = custody.load().unwrap_err();
        let expected_msg = format!("holds {} bytes", bytes.len());
        prop_assert!(err.0.contains(&expected_msg));
    }

    #[test]
    fn load_tightens_permissive_file_modes_to_0600(
        seed in any::<[u8; 32]>(),
        mode in permissive_mode_strategy(),
    ) {
        let dir = tempdir().unwrap();
        let custody = FileKeyCustody::new(dir.path().join("native-key"));
        std::fs::write(custody.path(), seed).unwrap();
        std::fs::set_permissions(custody.path(), std::fs::Permissions::from_mode(mode)).unwrap();

        let loaded = custody.load().unwrap().unwrap();
        prop_assert_eq!(loaded.to_bytes(), seed);
        prop_assert_eq!(file_mode(custody.path()), 0o600);
    }

    #[test]
    fn destroy_is_idempotent_and_allows_fresh_create(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
    ) {
        let dir = tempdir().unwrap();
        let mut custody = FileKeyCustody::new(dir.path().join("native-key"));

        // Destroy before any create is a no-op.
        custody.destroy().unwrap();
        prop_assert!(custody.load().unwrap().is_none());

        custody.create(&SigningKey::from_bytes(&seed_a)).unwrap();
        custody.destroy().unwrap();
        prop_assert!(!custody.path().exists());
        custody.destroy().unwrap();
        prop_assert!(custody.load().unwrap().is_none());

        // Creating again with a new key succeeds cleanly.
        custody.create(&SigningKey::from_bytes(&seed_b)).unwrap();
        prop_assert_eq!(custody.load().unwrap().unwrap().to_bytes(), seed_b);
        prop_assert_eq!(file_mode(custody.path()), 0o600);
    }
}
