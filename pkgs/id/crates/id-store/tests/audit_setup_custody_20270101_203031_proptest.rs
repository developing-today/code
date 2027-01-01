//! Property-based audit suite for `id_store::setup_custody` (run `20270101-203031`).
//!
//! Audited module: `pkgs/id/crates/id-store/src/setup_custody.rs`
//! Telemetry: model `Gemini` (runtime exposes only the generic name `Gemini`),
//! UTC `2027-01-01T20:30:31Z`, `America/Chicago` `2027-01-01T14:30:31-06:00`,
//! seed `Gemini|2027-01-01T20:30:31Z|2027-01-01T14:30:31-06:00`.
//!
//! Complementary coverage beyond existing `setup_custody` tests:
//! - Model-based state machine (`create` / `load` / `destroy` command traces)
//!   asserting equivalence with an in-memory `Option<[u8; 32]>` model and zero
//!   stray temp files beside the target key file.
//! - Invalid-length error diagnostics (`holds {len} bytes` + path display) and
//!   pinning current ordering where `set_permissions` does not run when the
//!   32-byte length check rejects the file.
//! - Pinning current `mode & 0o077 != 0` behavior: owner-only modes such as
//!   `0o700` remain unchanged while any non-zero group/other bit tightens to
//!   `0o600` (logged in `PROPOSED_ISSUES.md`).
//!
//! Refs #20411, #5884, #4405, #20785.

#[cfg(unix)]
mod unix_audit {
    use std::os::unix::fs::PermissionsExt as _;

    use ed25519_dalek::SigningKey;
    use id_core::setup_ceremony::KeyCustody;
    use id_store::setup_custody::FileKeyCustody;
    use proptest::prelude::*;

    #[derive(Debug, Clone)]
    enum Op {
        Create([u8; 32]),
        Load,
        Destroy,
    }

    fn arb_op() -> impl Strategy<Value = Op> {
        prop_oneof![
            any::<[u8; 32]>().prop_map(Op::Create),
            Just(Op::Load),
            Just(Op::Destroy),
        ]
    }

    fn read_mode(path: &std::path::Path) -> Result<u32, TestCaseError> {
        let meta = std::fs::metadata(path)
            .map_err(|err| TestCaseError::fail(format!("metadata failed: {err}")))?;
        Ok(meta.permissions().mode() & 0o777)
    }

    fn dir_entry_count(dir: &std::path::Path) -> Result<usize, TestCaseError> {
        let entries = std::fs::read_dir(dir)
            .map_err(|err| TestCaseError::fail(format!("read_dir failed: {err}")))?;
        let mut count: usize = 0;
        for entry in entries {
            let _item = entry
                .map_err(|err| TestCaseError::fail(format!("read_dir entry failed: {err}")))?;
            count = count.saturating_add(1);
        }
        Ok(count)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]

        /// Arbitrary `create` / `load` / `destroy` sequences match an exact
        /// `Option<[u8; 32]>` model, enforce mode `0o600` whenever present,
        /// and leave zero stray temporary files in the parent directory.
        #[test]
        fn state_machine_matches_model_and_leaves_no_stray_files(
            ops in prop::collection::vec(arb_op(), 1..20),
            filename in "[a-z0-9][a-z0-9_-]{0,18}",
        ) {
            let dir = tempfile::tempdir()
                .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
            let path = dir.path().join(filename);
            let mut custody = FileKeyCustody::new(&path);
            let mut model: Option<[u8; 32]> = None;

            for op in ops {
                match op {
                    Op::Create(seed) => {
                        let key = SigningKey::from_bytes(&seed);
                        let res = custody.create(&key);
                        if model.is_some() {
                            prop_assert!(res.is_err());
                        } else {
                            prop_assert!(res.is_ok());
                            model = Some(seed);
                        }
                    }
                    Op::Load => {
                        let loaded = custody
                            .load()
                            .map_err(|err| TestCaseError::fail(format!("load failed: {err}")))?
                            .map(|k| k.to_bytes());
                        prop_assert_eq!(loaded, model);
                    }
                    Op::Destroy => {
                        custody
                            .destroy()
                            .map_err(|err| TestCaseError::fail(format!("destroy failed: {err}")))?;
                        model = None;
                    }
                }

                let expected_entries: usize = if model.is_some() { 1 } else { 0 };
                prop_assert_eq!(dir_entry_count(dir.path())?, expected_entries);
                if model.is_some() {
                    prop_assert_eq!(read_mode(&path)?, 0o600);
                }
            }
        }

        /// When a key file has a non-32-byte length, `load` fails with a
        /// diagnostic naming both the byte count and path, and leaves the
        /// file's permissions unchanged (pinning current code order where
        /// length validation returns before `set_permissions`).
        #[test]
        fn invalid_length_error_reports_count_and_skips_chmod(
            len in (0usize..96usize).prop_filter("exclude valid 32-byte key", |l| *l != 32),
            fill in any::<u8>(),
            extra_bits in 0o001u32..=0o077u32,
        ) {
            let dir = tempfile::tempdir()
                .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
            let path = dir.path().join("bad-key");
            let initial_mode = 0o600u32 | extra_bits;
            std::fs::write(&path, vec![fill; len])
                .map_err(|err| TestCaseError::fail(format!("write failed: {err}")))?;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(initial_mode))
                .map_err(|err| TestCaseError::fail(format!("chmod failed: {err}")))?;

            let custody = FileKeyCustody::new(&path);
            let err = match custody.load() {
                Ok(_) => return Err(TestCaseError::fail("expected Err for non-32-byte key")),
                Err(err) => err,
            };

            let expected_count = format!("holds {len} bytes");
            let expected_path = format!("{}", path.display());
            prop_assert!(err.0.contains(&expected_count), "unexpected error: {}", err.0);
            prop_assert!(err.0.contains(&expected_path), "unexpected error: {}", err.0);
            prop_assert_eq!(read_mode(&path)?, initial_mode);
        }

        /// Current implementation checks `mode & 0o077 != 0`, so owner-only
        /// modes with zero group/world bits (including `0o700`) are preserved
        /// unchanged by `load`, whereas any group/world bit tightens to `0o600`.
        #[test]
        fn owner_only_exec_bit_preserved_when_group_world_bits_zero(
            seed in any::<[u8; 32]>(),
            exec_bit in prop_oneof![Just(0o000u32), Just(0o100u32)],
        ) {
            let dir = tempfile::tempdir()
                .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
            let path = dir.path().join("owner-mode-key");
            let target_mode = 0o600u32 | exec_bit;
            std::fs::write(&path, seed)
                .map_err(|err| TestCaseError::fail(format!("write failed: {err}")))?;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(target_mode))
                .map_err(|err| TestCaseError::fail(format!("chmod failed: {err}")))?;

            let custody = FileKeyCustody::new(&path);
            let loaded = custody
                .load()
                .map_err(|err| TestCaseError::fail(format!("load failed: {err}")))?
                .map(|k| k.to_bytes());
            prop_assert_eq!(loaded, Some(seed));
            prop_assert_eq!(read_mode(&path)?, target_mode);
        }
    }
}

#[cfg(not(unix))]
mod non_unix_audit {
    use ed25519_dalek::SigningKey;
    use id_core::setup_ceremony::KeyCustody;
    use id_store::setup_custody::FileKeyCustody;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(16))]

        #[test]
        fn non_unix_operations_always_refuse(seed in any::<[u8; 32]>()) {
            let mut custody = FileKeyCustody::new("non-unix-key");
            let key = SigningKey::from_bytes(&seed);

            for res in [
                custody.load().map(|_| ()),
                custody.create(&key),
                custody.destroy(),
            ] {
                let err = match res {
                    Ok(()) => return Err(TestCaseError::fail("expected Err on non-unix")),
                    Err(err) => err,
                };
                prop_assert!(err.0.contains("owner-only files"), "unexpected error: {}", err.0);
            }
        }
    }
}
