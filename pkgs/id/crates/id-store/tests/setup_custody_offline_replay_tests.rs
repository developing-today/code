//! Offline-replay verification tests for `id_store::setup_custody` (#20411, #5884).
//!
//! These deterministic, synchronous Unix tests verify owner-only (`0600`)
//! key-file publication without stray temp files, non-overwrite guarantees
//! under concurrent replay, exact 32-byte key-size validation, permission
//! tightening across lax modes, idempotent crash-abort destruction,
//! directory-collision rejection, and full interrupted/aborted setup ceremony
//! replay over `FileKeyCustody`.

#![cfg(unix)]

use std::error::Error;
use std::fs;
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

type TestResult = Result<(), Box<dyn Error>>;

fn file_mode(path: &Path) -> Result<u32, std::io::Error> {
    Ok(fs::metadata(path)?.permissions().mode() & 0o777)
}

#[derive(Debug, Default)]
struct ReplayJournal(Vec<GenesisArtefacts>);

impl GenesisPublisher for &mut ReplayJournal {
    fn published(&self, identity: &[u8; 32]) -> Result<Option<GenesisArtefacts>, PublishError> {
        Ok(self
            .0
            .iter()
            .find(|artefacts| artefacts.setup.statement.identity == *identity)
            .cloned())
    }

    fn publish(&mut self, artefacts: &GenesisArtefacts) -> Result<(), PublishError> {
        self.0.push(artefacts.clone());
        Ok(())
    }
}

struct DeterministicEntropy {
    seed_byte: u8,
}

impl CeremonyEntropy for DeterministicEntropy {
    fn key_seed(&mut self) -> [u8; 32] {
        [self.seed_byte; 32]
    }

    fn code_seed(&mut self, slot: RecoverySlot) -> [u8; RECOVERY_SEED_LEN] {
        [slot.index().wrapping_add(self.seed_byte); RECOVERY_SEED_LEN]
    }

    fn challenge_index(&mut self) -> usize {
        2
    }
}

#[test]
fn offline_replay_create_load_roundtrip_owner_only_and_no_stray_tempfiles() -> TestResult {
    let dir = tempfile::tempdir()?;
    let key_path = dir.path().join("native-id.key");
    let mut custody = FileKeyCustody::new(&key_path);

    assert_eq!(custody.path(), key_path.as_path());
    assert!(!key_path.exists());
    assert!(custody.load()?.is_none());

    let key = SigningKey::from_bytes(&[0x19; 32]);
    custody.create(&key)?;

    assert_eq!(file_mode(&key_path)?, 0o600);
    assert_eq!(fs::read(&key_path)?, key.to_bytes());
    assert_eq!(fs::read_dir(dir.path())?.count(), 1);

    let Some(loaded) = custody.load()? else {
        return Err("expected created key to load".into());
    };
    assert_eq!(loaded.to_bytes(), key.to_bytes());
    Ok(())
}

#[test]
fn offline_replay_create_never_overwrites_existing_key_on_concurrent_replay() -> TestResult {
    let dir = tempfile::tempdir()?;
    let key_path = dir.path().join("native-id.key");
    let mut custody = FileKeyCustody::new(&key_path);

    let original = SigningKey::from_bytes(&[0x21; 32]);
    let intruder = SigningKey::from_bytes(&[0x99; 32]);

    custody.create(&original)?;
    let err = match custody.create(&intruder) {
        Ok(()) => return Err("expected duplicate create to fail without overwriting".into()),
        Err(err) => err,
    };
    assert!(err.0.contains("already exists"), "unexpected error: {err}");

    let Some(loaded) = custody.load()? else {
        return Err("expected original key to remain readable".into());
    };
    assert_eq!(loaded.to_bytes(), original.to_bytes());
    Ok(())
}

#[test]
fn offline_replay_load_rejects_truncated_empty_and_oversized_key_files() -> TestResult {
    let dir = tempfile::tempdir()?;
    let key_path = dir.path().join("native-id.key");
    let custody = FileKeyCustody::new(&key_path);

    for len in [0_usize, 1, 16, 31, 33, 48, 64] {
        fs::write(&key_path, vec![0x5a_u8; len])?;
        fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600))?;
        let err = match custody.load() {
            Ok(_) => return Err(format!("expected {len}-byte file to be rejected").into()),
            Err(err) => err,
        };
        assert!(
            err.0.contains(&format!("holds {len} bytes")),
            "unexpected error for {len} bytes: {err}"
        );
    }
    Ok(())
}

#[test]
fn offline_replay_load_tightens_group_and_world_readable_modes_to_0600() -> TestResult {
    let dir = tempfile::tempdir()?;
    let key_path = dir.path().join("native-id.key");
    let custody = FileKeyCustody::new(&key_path);
    let seed = [0x3c_u8; 32];

    for lax_mode in [0o644_u32, 0o660, 0o666, 0o640, 0o604] {
        fs::write(&key_path, seed)?;
        fs::set_permissions(&key_path, fs::Permissions::from_mode(lax_mode))?;
        assert_eq!(file_mode(&key_path)?, lax_mode);

        let Some(loaded) = custody.load()? else {
            return Err("expected valid 32-byte key to load after tightening".into());
        };
        assert_eq!(loaded.to_bytes(), seed);
        assert_eq!(file_mode(&key_path)?, 0o600);
    }
    Ok(())
}

#[test]
fn offline_replay_destroy_is_idempotent_across_repeated_crash_aborts() -> TestResult {
    let dir = tempfile::tempdir()?;
    let key_path = dir.path().join("native-id.key");
    let mut custody = FileKeyCustody::new(&key_path);

    // Destroying before any file exists must succeed cleanly.
    custody.destroy()?;
    assert!(custody.load()?.is_none());

    let first = SigningKey::from_bytes(&[0x41; 32]);
    custody.create(&first)?;
    assert!(key_path.exists());

    custody.destroy()?;
    assert!(!key_path.exists());
    custody.destroy()?;
    assert!(custody.load()?.is_none());

    // After clean abort/destroy, a fresh key can be created at the same path.
    let second = SigningKey::from_bytes(&[0x42; 32]);
    custody.create(&second)?;
    let Some(loaded) = custody.load()? else {
        return Err("expected replacement key after destroy to load".into());
    };
    assert_eq!(loaded.to_bytes(), second.to_bytes());
    Ok(())
}

#[test]
fn offline_replay_load_and_create_reject_directory_at_key_path() -> TestResult {
    let dir = tempfile::tempdir()?;
    let key_path = dir.path().join("occupied-dir");
    fs::create_dir(&key_path)?;

    let mut custody = FileKeyCustody::new(&key_path);
    assert!(custody.load().is_err());
    assert!(
        custody
            .create(&SigningKey::from_bytes(&[0x55; 32]))
            .is_err()
    );
    assert!(key_path.is_dir());
    Ok(())
}

#[test]
fn offline_replay_interrupted_ceremony_resumes_with_same_key_and_publishes_verified_genesis()
-> TestResult {
    let dir = tempfile::tempdir()?;
    let key_path = dir.path().join("ceremony.key");
    let mut journal = ReplayJournal::default();
    let mut entropy = DeterministicEntropy { seed_byte: 0x67 };

    let Begin::Fresh(mut ceremony) =
        SetupCeremony::begin(FileKeyCustody::new(&key_path), &mut journal, &mut entropy)?
    else {
        return Err("expected fresh setup ceremony".into());
    };
    assert_eq!(file_mode(&key_path)?, 0o600);
    ceremony.attest_variant(CustodyVariant::B)?;
    drop(ceremony);

    // Replay begin after crash: must resume with the existing key rather than creating a new one.
    let mut replay_entropy = DeterministicEntropy { seed_byte: 0x99 };
    let Begin::Incomplete(incomplete) = SetupCeremony::begin(
        FileKeyCustody::new(&key_path),
        &mut journal,
        &mut replay_entropy,
    )?
    else {
        return Err("expected incomplete ceremony on replay".into());
    };
    let mut resumed = incomplete.resume();
    assert_eq!(resumed.stage(), CeremonyStage::KeyHeld);
    resumed.attest_variant(CustodyVariant::B)?;
    let shown = resumed.show_codes(&mut entropy)?;
    let canonical_code = shown.codes.code(shown.challenge).canonical().to_owned();
    resumed.prove_transcription(&canonical_code)?;
    let identity = resumed.publish(AdvisoryDay::containing(1_796_601_600))?;

    let expected_identity = SigningKey::from_bytes(&[0x67; 32])
        .verifying_key()
        .to_bytes();
    assert_eq!(identity, expected_identity);
    drop(resumed);

    let Some(record) = journal.0.first() else {
        return Err("expected published genesis artefacts in journal".into());
    };
    verify_setup(&record.setup, &record.recovery_set)?;

    // Replaying begin after publication must report AlreadyCreated.
    assert!(matches!(
        SetupCeremony::begin(
            FileKeyCustody::new(&key_path),
            &mut journal,
            &mut replay_entropy
        )?,
        Begin::AlreadyCreated { .. }
    ));
    Ok(())
}

#[test]
fn offline_replay_aborted_ceremony_removes_key_and_allows_clean_fresh_restart() -> TestResult {
    let dir = tempfile::tempdir()?;
    let key_path = dir.path().join("aborted.key");
    let mut journal = ReplayJournal::default();
    let mut first_entropy = DeterministicEntropy { seed_byte: 0x71 };

    let Begin::Fresh(ceremony) = SetupCeremony::begin(
        FileKeyCustody::new(&key_path),
        &mut journal,
        &mut first_entropy,
    )?
    else {
        return Err("expected fresh setup ceremony".into());
    };
    assert!(key_path.exists());
    ceremony
        .abort()
        .map_err(|e| format!("ceremony abort failed: {}", e.1))?;
    assert!(!key_path.exists());
    assert!(journal.0.is_empty());

    let mut second_entropy = DeterministicEntropy { seed_byte: 0x72 };
    let Begin::Fresh(restarted) = SetupCeremony::begin(
        FileKeyCustody::new(&key_path),
        &mut journal,
        &mut second_entropy,
    )?
    else {
        return Err("expected clean fresh restart after abort".into());
    };
    assert_eq!(file_mode(&key_path)?, 0o600);
    restarted
        .abort()
        .map_err(|e| format!("ceremony abort failed: {}", e.1))?;
    assert!(!key_path.exists());
    Ok(())
}
