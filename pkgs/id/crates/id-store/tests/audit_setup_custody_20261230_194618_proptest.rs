//! Additive property-based audit tests for `id_store::setup_custody::FileKeyCustody`.
//!
//! Validates cross-platform path/value semantics and (on Unix) arbitrary-seed
//! create/load round-trips, non-overwrite guarantees, arbitrary non-32-byte
//! length rejection, group/world permission tightening to `0600`, idempotent
//! destroy + re-create lifecycles, and missing-parent/directory error handling.

use std::path::PathBuf;

use id_store::setup_custody::FileKeyCustody;
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_file_key_custody_path_clone_eq_and_debug(
        seg_a in "[a-zA-Z0-9_-]{1,16}",
        seg_b in "[a-zA-Z0-9_-]{1,16}",
    ) {
        let path_a = PathBuf::from(&seg_a);
        let path_b = PathBuf::from(&seg_b);

        let custody_a = FileKeyCustody::new(path_a.clone());
        let custody_b = FileKeyCustody::new(path_b);
        let cloned_a = custody_a.clone();

        prop_assert_eq!(custody_a.path(), path_a.as_path());
        prop_assert_eq!(&custody_a, &cloned_a);
        prop_assert_eq!(custody_a == custody_b, seg_a == seg_b);

        let rendered = format!("{custody_a:?}");
        prop_assert!(!rendered.is_empty());
        prop_assert!(rendered.contains(&seg_a));
    }
}

#[cfg(unix)]
mod unix_proptests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;

    use ed25519_dalek::SigningKey;
    use id_core::setup_ceremony::KeyCustody;
    use id_store::setup_custody::FileKeyCustody;
    use proptest::prelude::*;
    use tempfile::tempdir;

    fn file_mode(path: &std::path::Path) -> Result<u32, TestCaseError> {
        let meta = fs::metadata(path)
            .map_err(|err| TestCaseError::fail(format!("metadata failed: {err}")))?;
        Ok(meta.permissions().mode() & 0o777)
    }

    #[test]
    fn create_fails_cleanly_when_parent_directory_missing() -> Result<(), String> {
        let dir = tempdir().map_err(|err| format!("tempdir: {err}"))?;
        let missing_parent = dir.path().join("does-not-exist").join("native-key");
        let mut custody = FileKeyCustody::new(&missing_parent);
        let key = SigningKey::from_bytes(&[0x5A; 32]);

        match custody.create(&key) {
            Ok(()) => Err(String::from(
                "expected create() to fail when parent directory is missing",
            )),
            Err(err) => {
                if err.0.contains("could not write key file") {
                    Ok(())
                } else {
                    Err(format!("unexpected error message: {}", err.0))
                }
            }
        }
    }

    #[test]
    fn load_and_destroy_fail_cleanly_when_target_is_a_directory() -> Result<(), String> {
        let dir = tempdir().map_err(|err| format!("tempdir: {err}"))?;
        let target_dir = dir.path().join("not-a-file");
        fs::create_dir(&target_dir).map_err(|err| format!("create_dir: {err}"))?;
        let mut custody = FileKeyCustody::new(&target_dir);

        if custody.load().is_ok() {
            return Err(String::from(
                "expected load() to fail when target path is a directory",
            ));
        }
        if custody.destroy().is_ok() {
            return Err(String::from(
                "expected destroy() to fail when target path is a directory",
            ));
        }
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn prop_create_load_roundtrip_preserves_arbitrary_seed_and_mode_0600(
            seed in any::<[u8; 32]>(),
            name in "[a-zA-Z0-9_-]{1,24}",
        ) {
            let dir = tempdir()
                .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
            let path = dir.path().join(name);
            let mut custody = FileKeyCustody::new(&path);

            let initial = custody
                .load()
                .map_err(|err| TestCaseError::fail(format!("initial load failed: {err}")))?;
            prop_assert!(initial.is_none());

            let key = SigningKey::from_bytes(&seed);
            custody
                .create(&key)
                .map_err(|err| TestCaseError::fail(format!("create failed: {err}")))?;

            prop_assert_eq!(file_mode(&path)?, 0o600);

            let raw = fs::read(&path)
                .map_err(|err| TestCaseError::fail(format!("fs::read failed: {err}")))?;
            // Hoist out of prop_assert_eq!: comparing against a slice of the
            // temporary `key.to_bytes()` array is E0716 (temporary dropped
            // while borrowed) because the macro borrows its arguments.
            let key_bytes = key.to_bytes();
            prop_assert_eq!(raw.as_slice(), key_bytes.as_slice());

            let loaded = custody
                .load()
                .map_err(|err| TestCaseError::fail(format!("load after create failed: {err}")))?;
            let Some(loaded_key) = loaded else {
                return Err(TestCaseError::fail(String::from(
                    "load returned None after create",
                )));
            };
            prop_assert_eq!(loaded_key.to_bytes(), seed);

            let entry_count = fs::read_dir(dir.path())
                .map_err(|err| TestCaseError::fail(format!("read_dir failed: {err}")))?
                .count();
            prop_assert_eq!(entry_count, 1);
        }

        #[test]
        fn prop_create_never_overwrites_existing_key_with_second_seed(
            first_seed in any::<[u8; 32]>(),
            second_seed in any::<[u8; 32]>(),
        ) {
            let dir = tempdir()
                .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
            let path = dir.path().join("native-key");
            let mut custody = FileKeyCustody::new(&path);

            let first = SigningKey::from_bytes(&first_seed);
            let second = SigningKey::from_bytes(&second_seed);
            custody
                .create(&first)
                .map_err(|err| TestCaseError::fail(format!("first create failed: {err}")))?;

            let Err(err) = custody.create(&second) else {
                return Err(TestCaseError::fail(String::from(
                    "second create unexpectedly succeeded over existing key",
                )));
            };
            prop_assert!(err.0.contains("already exists"));
            prop_assert_eq!(file_mode(&path)?, 0o600);

            let loaded = custody
                .load()
                .map_err(|e| TestCaseError::fail(format!("load after failed overwrite: {e}")))?;
            let Some(loaded_key) = loaded else {
                return Err(TestCaseError::fail(String::from(
                    "existing key vanished after refused overwrite",
                )));
            };
            prop_assert_eq!(loaded_key.to_bytes(), first_seed);
        }

        #[test]
        fn prop_load_rejects_any_non_32_byte_file(
            bad_bytes in prop_oneof![
                prop::collection::vec(any::<u8>(), 0..32),
                prop::collection::vec(any::<u8>(), 33..=128),
            ],
        ) {
            let dir = tempdir()
                .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
            let path = dir.path().join("native-key");
            fs::write(&path, &bad_bytes)
                .map_err(|err| TestCaseError::fail(format!("fs::write failed: {err}")))?;

            let custody = FileKeyCustody::new(&path);
            let Err(err) = custody.load() else {
                return Err(TestCaseError::fail(format!(
                    "load unexpectedly accepted {}-byte file",
                    bad_bytes.len()
                )));
            };
            let expected = format!("holds {} bytes", bad_bytes.len());
            prop_assert!(err.0.contains(&expected));
        }

        #[test]
        fn prop_load_tightens_any_group_or_world_permission_bits_to_0600(
            seed in any::<[u8; 32]>(),
            extra_bits in 1_u32..=0o077_u32,
        ) {
            let dir = tempdir()
                .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
            let path = dir.path().join("native-key");
            fs::write(&path, seed)
                .map_err(|err| TestCaseError::fail(format!("fs::write failed: {err}")))?;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600 | extra_bits))
                .map_err(|err| TestCaseError::fail(format!("set_permissions failed: {err}")))?;

            let custody = FileKeyCustody::new(&path);
            let loaded = custody
                .load()
                .map_err(|err| TestCaseError::fail(format!("load failed: {err}")))?;
            let Some(loaded_key) = loaded else {
                return Err(TestCaseError::fail(String::from(
                    "load returned None for existing 32-byte key",
                )));
            };
            prop_assert_eq!(loaded_key.to_bytes(), seed);
            prop_assert_eq!(file_mode(&path)?, 0o600);
        }

        #[test]
        fn prop_destroy_is_idempotent_and_allows_fresh_recreate(
            first_seed in any::<[u8; 32]>(),
            second_seed in any::<[u8; 32]>(),
            extra_destroys in 0_usize..=3_usize,
        ) {
            let dir = tempdir()
                .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
            let path = dir.path().join("native-key");
            let mut custody = FileKeyCustody::new(&path);

            custody
                .create(&SigningKey::from_bytes(&first_seed))
                .map_err(|err| TestCaseError::fail(format!("first create failed: {err}")))?;
            custody
                .destroy()
                .map_err(|err| TestCaseError::fail(format!("first destroy failed: {err}")))?;
            prop_assert!(!path.exists());

            for _ in 0..extra_destroys {
                custody
                    .destroy()
                    .map_err(|err| TestCaseError::fail(format!("repeat destroy failed: {err}")))?;
            }

            let after_destroy = custody
                .load()
                .map_err(|err| TestCaseError::fail(format!("load after destroy failed: {err}")))?;
            prop_assert!(after_destroy.is_none());

            custody
                .create(&SigningKey::from_bytes(&second_seed))
                .map_err(|err| TestCaseError::fail(format!("recreate failed: {err}")))?;
            prop_assert_eq!(file_mode(&path)?, 0o600);

            let reloaded = custody
                .load()
                .map_err(|err| TestCaseError::fail(format!("load after recreate failed: {err}")))?;
            let Some(loaded_key) = reloaded else {
                return Err(TestCaseError::fail(String::from(
                    "load returned None after recreate",
                )));
            };
            prop_assert_eq!(loaded_key.to_bytes(), second_seed);
        }
    }
}

#[cfg(not(unix))]
mod non_unix_tests {
    use ed25519_dalek::SigningKey;
    use id_core::setup_ceremony::KeyCustody;
    use id_store::setup_custody::FileKeyCustody;

    #[test]
    fn non_unix_refuses_all_custody_operations() -> Result<(), String> {
        let mut custody = FileKeyCustody::new("native-key");
        let key = SigningKey::from_bytes(&[1; 32]);

        let Err(load_err) = custody.load() else {
            return Err(String::from("expected load() to fail on non-Unix"));
        };
        let Err(create_err) = custody.create(&key) else {
            return Err(String::from("expected create() to fail on non-Unix"));
        };
        let Err(destroy_err) = custody.destroy() else {
            return Err(String::from("expected destroy() to fail on non-Unix"));
        };

        for err in [load_err, create_err, destroy_err] {
            if !err.0.contains("owner-only files") {
                return Err(format!("unexpected non-Unix error: {}", err.0));
            }
        }
        Ok(())
    }
}
