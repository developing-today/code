#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_store::setup_custody` (run 053119).
//!
//! Covers:
//! - `FileKeyCustody::create` / `load` round-trip, `0600` owner-only permissions, and no-overwrite guarantee
//! - Rejection of any file whose length is not exactly 32 bytes
//! - Permission tightening from any group/world-accessible mode back to `0600`
//! - Idempotent `destroy` before and after creation

#[cfg(unix)]
mod unix_proptests {
    use std::os::unix::fs::PermissionsExt as _;

    use ed25519_dalek::SigningKey;
    use id_core::setup_ceremony::KeyCustody;
    use id_store::setup_custody::FileKeyCustody;
    use proptest::prelude::*;

    fn file_mode(path: &std::path::Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn create_load_roundtrip_sets_0600_and_never_overwrites(
            seed_a in any::<[u8; 32]>(),
            seed_b in any::<[u8; 32]>(),
        ) {
            prop_assume!(seed_a != seed_b);
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("native-id.key");
            let mut custody = FileKeyCustody::new(&path);
            prop_assert_eq!(custody.path(), path.as_path());
            prop_assert!(custody.load().unwrap().is_none());

            let key_a = SigningKey::from_bytes(&seed_a);
            let key_b = SigningKey::from_bytes(&seed_b);

            custody.create(&key_a).unwrap();
            prop_assert_eq!(file_mode(&path), 0o600);
            prop_assert_eq!(
                custody.load().unwrap().unwrap().to_bytes(),
                seed_a
            );

            // Second create must fail and preserve key_a untouched.
            let err = custody.create(&key_b).unwrap_err();
            prop_assert!(err.0.contains("already exists"));
            prop_assert_eq!(
                custody.load().unwrap().unwrap().to_bytes(),
                seed_a
            );
        }

        #[test]
        fn load_rejects_any_non_32_byte_key_file(
            len in (0usize..=128usize).prop_filter("not 32", |l| *l != 32),
            fill in any::<u8>(),
        ) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("bad-len.key");
            std::fs::write(&path, vec![fill; len]).unwrap();

            let custody = FileKeyCustody::new(&path);
            let err = custody.load().unwrap_err();
            let matched = err.0.contains(&format!("holds {len} bytes"));
            prop_assert!(matched);
        }

        #[test]
        fn load_tightens_any_group_or_world_bits_to_0600(
            seed in any::<[u8; 32]>(),
            extra_bits in 1u32..=0o077u32,
        ) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("loose.key");
            std::fs::write(&path, seed).unwrap();
            std::fs::set_permissions(
                &path,
                std::fs::Permissions::from_mode(0o600 | extra_bits),
            )
            .unwrap();

            let custody = FileKeyCustody::new(&path);
            let loaded = custody.load().unwrap().unwrap();
            prop_assert_eq!(loaded.to_bytes(), seed);
            prop_assert_eq!(file_mode(&path), 0o600);
        }

        #[test]
        fn destroy_is_idempotent_before_and_after_create(
            seed in any::<[u8; 32]>(),
        ) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("ephemeral.key");
            let mut custody = FileKeyCustody::new(&path);

            // Destroy on missing file succeeds.
            custody.destroy().unwrap();
            prop_assert!(!path.exists());

            // Create, destroy, and destroy again.
            custody.create(&SigningKey::from_bytes(&seed)).unwrap();
            prop_assert!(path.exists());
            custody.destroy().unwrap();
            prop_assert!(!path.exists());
            custody.destroy().unwrap();
            prop_assert!(custody.load().unwrap().is_none());
        }
    }
}
