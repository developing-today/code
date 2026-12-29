//! Property-based audit tests for `id_store::setup_custody` (#20411, #5884, #4405, #20785).
//!
//! Validates:
//! 1. `FileKeyCustody::create` + `load` 32-byte Ed25519 round-trip, `0o600` mode,
//!    and zero leftover temp files in the parent directory.
//! 2. No-overwrite guarantee: `create` fails closed with `"already exists"` when a
//!    key file is already present and preserves the original secret intact.
//! 3. Strict 32-byte length enforcement: `load` refuses truncated or oversized files.
//! 4. Permission tightening: `load` restricts any group/world-accessible key file
//!    mode bits (`mode & 0o077 != 0`) back to `0o600`.
//! 5. Idempotent `destroy` (on missing and existing paths) and clean re-creation
//!    after destruction.
//! 6. End-to-end `SetupCeremony` begin/interrupt/resume/publish and abort lifecycles
//!    backed by `FileKeyCustody` across randomized entropy seeds.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[cfg(unix)]
mod unix_props {
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::Path;

    use ed25519_dalek::SigningKey;
    use id_core::recovery_codes::{RECOVERY_SEED_LEN, RecoverySlot};
    use id_core::setup_ceremony::{
        Begin, CeremonyEntropy, CeremonyStage, GenesisPublisher, KeyCustody, PublishError,
        SetupCeremony,
    };
    use id_core::setup_statement::{AdvisoryDay, CustodyVariant, GenesisArtefacts, verify_setup};
    use id_store::setup_custody::FileKeyCustody;
    use proptest::prelude::*;

    fn file_mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[derive(Debug, Default)]
    struct MemoryJournal(Vec<GenesisArtefacts>);

    impl GenesisPublisher for &mut MemoryJournal {
        fn published(&self, identity: &[u8; 32]) -> Result<Option<GenesisArtefacts>, PublishError> {
            Ok(self
                .0
                .iter()
                .find(|a| a.setup.statement.identity == *identity)
                .cloned())
        }

        fn publish(&mut self, artefacts: &GenesisArtefacts) -> Result<(), PublishError> {
            self.0.push(artefacts.clone());
            Ok(())
        }
    }

    struct SeededEntropy {
        key_seed: [u8; 32],
        code_salt: u8,
        challenge_index: usize,
    }

    impl CeremonyEntropy for SeededEntropy {
        fn key_seed(&mut self) -> [u8; 32] {
            self.key_seed
        }

        fn code_seed(&mut self, slot: RecoverySlot) -> [u8; RECOVERY_SEED_LEN] {
            [slot.index().wrapping_add(self.code_salt); RECOVERY_SEED_LEN]
        }

        fn challenge_index(&mut self) -> usize {
            self.challenge_index
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn prop_create_load_roundtrip_and_owner_only_mode(
            seed in any::<[u8; 32]>(),
            suffix in "[a-z0-9_-]{1,16}",
        ) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join(format!("key-{suffix}"));
            let mut custody = FileKeyCustody::new(&path);

            prop_assert_eq!(custody.path(), path.as_path());
            prop_assert_eq!(custody.clone(), custody.clone());
            prop_assert!(format!("{custody:?}").contains("FileKeyCustody"), "expected the asserted condition to hold");
            prop_assert!(custody.load().unwrap().is_none());
            prop_assert!(!path.exists());

            let key = SigningKey::from_bytes(&seed);
            custody.create(&key).unwrap();

            prop_assert_eq!(file_mode(custody.path()), 0o600);
            let stored_bytes = std::fs::read(custody.path()).unwrap();
            prop_assert_eq!(stored_bytes.as_slice(), seed.as_slice());
            prop_assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);

            let loaded = custody.load().unwrap().unwrap();
            prop_assert_eq!(loaded.to_bytes(), seed);
        }

        #[test]
        fn prop_create_never_overwrites_existing_key(
            seed_a in any::<[u8; 32]>(),
            seed_b in any::<[u8; 32]>(),
        ) {
            prop_assume!(seed_a != seed_b);
            let dir = tempfile::tempdir().unwrap();
            let mut custody = FileKeyCustody::new(dir.path().join("native-key"));

            let key_a = SigningKey::from_bytes(&seed_a);
            let key_b = SigningKey::from_bytes(&seed_b);
            custody.create(&key_a).unwrap();

            let err = custody.create(&key_b).unwrap_err();
            prop_assert!(err.0.contains("already exists"), "unexpected error: {err}");
            prop_assert_eq!(file_mode(custody.path()), 0o600);
            prop_assert_eq!(custody.load().unwrap().unwrap().to_bytes(), seed_a);
        }

        #[test]
        fn prop_load_refuses_non_32_byte_files(
            payload in proptest::collection::vec(any::<u8>(), 0..=128)
                .prop_filter("length must not be 32", |v| v.len() != 32),
        ) {
            let dir = tempfile::tempdir().unwrap();
            let custody = FileKeyCustody::new(dir.path().join("bad-len-key"));
            std::fs::write(custody.path(), &payload).unwrap();
            std::fs::set_permissions(custody.path(), std::fs::Permissions::from_mode(0o600))
                .unwrap();

            let err = custody.load().unwrap_err();
            let expected_len_msg = format!("holds {} bytes", payload.len());
            prop_assert!(err.0.contains(&expected_len_msg), "unexpected error: {err}");
            prop_assert!(err.0.contains("not a 32-byte key"), "unexpected error: {err}");
        }

        #[test]
        fn prop_load_tightens_any_group_or_world_bits_to_0600(
            seed in any::<[u8; 32]>(),
            extra_bits in 1u32..=0o077u32,
        ) {
            let dir = tempfile::tempdir().unwrap();
            let custody = FileKeyCustody::new(dir.path().join("loose-key"));
            std::fs::write(custody.path(), seed).unwrap();
            let loose_mode = 0o600 | extra_bits;
            std::fs::set_permissions(custody.path(), std::fs::Permissions::from_mode(loose_mode))
                .unwrap();
            prop_assert_ne!(file_mode(custody.path()) & 0o077, 0);

            let loaded = custody.load().unwrap().unwrap();
            prop_assert_eq!(loaded.to_bytes(), seed);
            prop_assert_eq!(file_mode(custody.path()), 0o600);
        }

        #[test]
        fn prop_destroy_idempotent_and_recreate_with_new_key(
            seed_a in any::<[u8; 32]>(),
            seed_b in any::<[u8; 32]>(),
            repeat_destroys in 1usize..=5,
        ) {
            let dir = tempfile::tempdir().unwrap();
            let mut custody = FileKeyCustody::new(dir.path().join("lifecycle-key"));

            // Destroying before any file exists succeeds.
            custody.destroy().unwrap();
            prop_assert!(custody.load().unwrap().is_none());

            custody.create(&SigningKey::from_bytes(&seed_a)).unwrap();
            for _ in 0..repeat_destroys {
                custody.destroy().unwrap();
            }
            prop_assert!(!custody.path().exists());
            prop_assert!(custody.load().unwrap().is_none());

            // Recreating after destroy succeeds with a new key.
            custody.create(&SigningKey::from_bytes(&seed_b)).unwrap();
            prop_assert_eq!(file_mode(custody.path()), 0o600);
            prop_assert_eq!(custody.load().unwrap().unwrap().to_bytes(), seed_b);
        }

        #[test]
        fn prop_setup_ceremony_roundtrip_and_abort_over_file_custody(
            key_seed in any::<[u8; 32]>(),
            code_salt in any::<u8>(),
            challenge_index in 0usize..8,
            day_offset in 0i64..365,
        ) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("ceremony-key");
            let mut journal = MemoryJournal::default();
            let mut entropy = SeededEntropy {
                key_seed,
                code_salt,
                challenge_index,
            };

            let Begin::Fresh(mut ceremony) =
                SetupCeremony::begin(FileKeyCustody::new(&path), &mut journal, &mut entropy)
                    .unwrap()
            else {
                prop_assert!(false, "expected Begin::Fresh");
                unreachable!();
            };
            prop_assert_eq!(file_mode(&path), 0o600);
            ceremony.attest_variant(CustodyVariant::B).unwrap();
            drop(ceremony);

            // Interrupt & resume over the persisted key file.
            let Begin::Incomplete(incomplete) =
                SetupCeremony::begin(FileKeyCustody::new(&path), &mut journal, &mut entropy)
                    .unwrap()
            else {
                prop_assert!(false, "expected Begin::Incomplete");
                unreachable!();
            };
            let mut resumed = incomplete.resume();
            prop_assert_eq!(resumed.stage(), CeremonyStage::KeyHeld);
            resumed.attest_variant(CustodyVariant::B).unwrap();
            let shown = resumed.show_codes(&mut entropy).unwrap();
            let canonical = shown.codes.code(shown.challenge).canonical().to_owned();
            resumed.prove_transcription(&canonical).unwrap();
            let timestamp = 1_796_601_600i64 + day_offset * 86_400;
            let identity = resumed.publish(AdvisoryDay::containing(timestamp as u64)).unwrap();
            prop_assert_eq!(
                identity,
                SigningKey::from_bytes(&key_seed).verifying_key().to_bytes()
            );
            drop(resumed);

            let record = journal.0.first().unwrap();
            prop_assert!(verify_setup(&record.setup, &record.recovery_set).is_ok());
            prop_assert!(matches!(
                SetupCeremony::begin(FileKeyCustody::new(&path), &mut journal, &mut entropy)
                    .unwrap(),
                Begin::AlreadyCreated { .. }
            ), "expected the asserted condition to hold");

            // Abort on a separate key path removes the key file cleanly.
            let abort_path = dir.path().join("abort-key");
            let Begin::Fresh(to_abort) =
                SetupCeremony::begin(FileKeyCustody::new(&abort_path), &mut journal, &mut entropy)
                    .unwrap()
            else {
                prop_assert!(false, "expected Begin::Fresh for abort path");
                unreachable!();
            };
            to_abort.abort().unwrap();
            prop_assert!(!abort_path.exists());
            prop_assert!(FileKeyCustody::new(&abort_path).load().unwrap().is_none());
        }
    }
}

#[cfg(not(unix))]
mod non_unix_tests {
    use ed25519_dalek::SigningKey;
    use id_core::setup_ceremony::KeyCustody;
    use id_store::setup_custody::FileKeyCustody;

    #[test]
    fn non_unix_refuses_all_custody_operations() {
        let mut custody = FileKeyCustody::new("native-key");
        let key = SigningKey::from_bytes(&[1u8; 32]);
        assert!(custody.load().unwrap_err().0.contains("refusing"));
        assert!(custody.create(&key).unwrap_err().0.contains("refusing"));
        assert!(custody.destroy().unwrap_err().0.contains("refusing"));
    }
}
