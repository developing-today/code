//! Pass-5 property-based audit tests for `id_store::setup_custody` (`FileKeyCustody`).
//!
//! Run telemetry: model=Gemini, utc=2026-12-31T01:42:56Z, local=2026-12-30T19:42:56-06:00.
//! Refs #20411, Refs #5884.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use id_store::setup_custody::FileKeyCustody;
use proptest::prelude::*;

#[cfg(unix)]
mod unix_props {
    use std::os::unix::fs::PermissionsExt as _;

    use ed25519_dalek::SigningKey;
    use id_core::setup_ceremony::KeyCustody;
    use id_store::setup_custody::FileKeyCustody;
    use proptest::prelude::*;

    fn file_mode(path: &std::path::Path) -> Result<u32, TestCaseError> {
        let meta = std::fs::metadata(path)
            .map_err(|err| TestCaseError::fail(format!("metadata failed: {err}")))?;
        Ok(meta.permissions().mode() & 0o777)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn prop_unix_create_load_roundtrip_and_mode_0600(
            seed in any::<[u8; 32]>(),
            stem in "[a-z0-9_-]{1,24}",
        ) {
            let dir = tempfile::tempdir()
                .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
            let path = dir.path().join(format!("{stem}.key"));
            let mut custody = FileKeyCustody::new(&path);

            prop_assert_eq!(custody.path(), path.as_path());
            let initial = custody
                .load()
                .map_err(|err| TestCaseError::fail(format!("initial load failed: {err}")))?;
            prop_assert!(initial.is_none());

            let key = SigningKey::from_bytes(&seed);
            custody
                .create(&key)
                .map_err(|err| TestCaseError::fail(format!("create failed: {err}")))?;

            prop_assert_eq!(file_mode(custody.path())?, 0o600);
            let raw = std::fs::read(custody.path())
                .map_err(|err| TestCaseError::fail(format!("raw read failed: {err}")))?;
            prop_assert_eq!(raw.as_slice(), &seed);

            let loaded = custody
                .load()
                .map_err(|err| TestCaseError::fail(format!("reload failed: {err}")))?;
            let Some(loaded_key) = loaded else {
                return Err(TestCaseError::fail("expected Some(SigningKey) after create"));
            };
            prop_assert_eq!(loaded_key.to_bytes(), seed);

            let entries = std::fs::read_dir(dir.path())
                .map_err(|err| TestCaseError::fail(format!("read_dir failed: {err}")))?
                .count();
            prop_assert_eq!(entries, 1);
        }

        #[test]
        fn prop_unix_create_never_overwrites_existing_key(
            first_seed in any::<[u8; 32]>(),
            second_seed in any::<[u8; 32]>(),
        ) {
            let dir = tempfile::tempdir()
                .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
            let mut custody = FileKeyCustody::new(dir.path().join("native-key"));
            let first = SigningKey::from_bytes(&first_seed);
            let second = SigningKey::from_bytes(&second_seed);

            custody
                .create(&first)
                .map_err(|err| TestCaseError::fail(format!("first create failed: {err}")))?;

            let Err(err) = custody.create(&second) else {
                return Err(TestCaseError::fail("second create unexpectedly succeeded"));
            };
            prop_assert!(err.0.contains("already exists"), "unexpected error: {err}");

            let loaded = custody
                .load()
                .map_err(|err| TestCaseError::fail(format!("load failed: {err}")))?;
            let Some(loaded_key) = loaded else {
                return Err(TestCaseError::fail("missing key after failed overwrite"));
            };
            prop_assert_eq!(loaded_key.to_bytes(), first_seed);
        }

        #[test]
        fn prop_unix_load_rejects_any_non_32_byte_length(
            payload in prop_oneof![
                proptest::collection::vec(any::<u8>(), 0..=31),
                proptest::collection::vec(any::<u8>(), 33..=128),
            ],
        ) {
            let dir = tempfile::tempdir()
                .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
            let custody = FileKeyCustody::new(dir.path().join("bad-key"));
            std::fs::write(custody.path(), &payload)
                .map_err(|err| TestCaseError::fail(format!("write failed: {err}")))?;

            let Err(err) = custody.load() else {
                return Err(TestCaseError::fail("expected load error for non-32-byte key"));
            };
            let expected_msg = format!("holds {} bytes", payload.len());
            prop_assert!(err.0.contains(&expected_msg), "unexpected error: {err}");
        }

        #[test]
        fn prop_unix_load_tightens_permissive_group_or_world_bits(
            seed in any::<[u8; 32]>(),
            extra_bits in 1u32..=0o077u32,
        ) {
            let dir = tempfile::tempdir()
                .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
            let custody = FileKeyCustody::new(dir.path().join("loose-key"));
            std::fs::write(custody.path(), seed)
                .map_err(|err| TestCaseError::fail(format!("write failed: {err}")))?;
            std::fs::set_permissions(
                custody.path(),
                std::fs::Permissions::from_mode(0o600 | extra_bits),
            )
            .map_err(|err| TestCaseError::fail(format!("chmod failed: {err}")))?;

            let loaded = custody
                .load()
                .map_err(|err| TestCaseError::fail(format!("load failed: {err}")))?;
            let Some(loaded_key) = loaded else {
                return Err(TestCaseError::fail("expected Some(SigningKey)"));
            };
            prop_assert_eq!(loaded_key.to_bytes(), seed);
            prop_assert_eq!(file_mode(custody.path())?, 0o600);
        }

        #[test]
        fn prop_unix_destroy_is_idempotent_across_repetitions(
            seed in any::<[u8; 32]>(),
            extra_destroys in 1usize..=4usize,
        ) {
            let dir = tempfile::tempdir()
                .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
            let mut custody = FileKeyCustody::new(dir.path().join("ephemeral-key"));
            custody
                .create(&SigningKey::from_bytes(&seed))
                .map_err(|err| TestCaseError::fail(format!("create failed: {err}")))?;

            custody
                .destroy()
                .map_err(|err| TestCaseError::fail(format!("first destroy failed: {err}")))?;
            prop_assert!(!custody.path().exists());

            for _ in 0..extra_destroys {
                custody
                    .destroy()
                    .map_err(|err| TestCaseError::fail(format!("repeat destroy failed: {err}")))?;
            }
            let after = custody
                .load()
                .map_err(|err| TestCaseError::fail(format!("load after destroy failed: {err}")))?;
            prop_assert!(after.is_none());
        }
    }
}

#[cfg(not(unix))]
#[test]
fn non_unix_platform_refuses_all_custody_operations() {
    use ed25519_dalek::SigningKey;
    use id_core::setup_ceremony::KeyCustody;

    let mut custody = FileKeyCustody::new("non-unix-key");
    let key = SigningKey::from_bytes(&[7u8; 32]);
    assert!(custody.load().is_err());
    assert!(custody.create(&key).is_err());
    assert!(custody.destroy().is_err());
}

proptest! {
    #[test]
    fn prop_value_semantics_path_clone_eq_debug(stem in "[a-z0-9_-]{1,32}") {
        let path = PathBuf::from(&stem);
        let custody = FileKeyCustody::new(path.clone());
        let cloned = custody.clone();
        prop_assert_eq!(custody.path(), path.as_path());
        prop_assert_eq!(&custody, &cloned);
        let custody_debug = format!("{custody:?}");
        prop_assert!(!custody_debug.is_empty());
    }
}
