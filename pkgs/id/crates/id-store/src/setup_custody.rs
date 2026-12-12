//! Device-local custody of a native ID's secret key for the setup
//! ceremony (#20411; design #5884 §3).
//!
//! [`FileKeyCustody`] is the [`KeyCustody`] the ceremony in
//! [`id_core::setup_ceremony`] runs over on a real device: one key file
//! holding the 32-byte raw Ed25519 secret, owner-only (`0600`), written
//! through the same publish-without-replace path as the node key
//! ([`crate::store::write_private_file`]).
//!
//! - **An existing key file is never overwritten.** `create` publishes
//!   with a hard link, which fails rather than replacing a file that
//!   appeared in the meantime, so the ceremony's "never generate over a
//!   held key" rule holds even against a concurrent setup.
//! - **A key file anyone else can read is refused, not used.** `load`
//!   tightens group- or world-accessible permissions to `0600` the way
//!   the node key does, and refuses the key if it cannot.
//! - **A truncated or oversized file is not a key.** `load` refuses any
//!   file that is not exactly 32 bytes.
//! - **Destroy is idempotent.** Deleting a key file that is already gone
//!   succeeds, so an abort can be retried after a crash.
//!
//! This custody is only offered on Unix, where owner-only permissions are
//! enforceable; elsewhere every operation is refused.

use std::path::{Path, PathBuf};

use ed25519_dalek::SigningKey;
use id_core::setup_ceremony::{CustodyError, KeyCustody};

/// A native ID key file at a fixed path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileKeyCustody {
    path: PathBuf,
}

impl FileKeyCustody {
    /// Custody of the key file at `path`. Nothing is read or written
    /// until the ceremony asks.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// The key file's path.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

fn custody_error(action: &str, path: &Path, error: &std::io::Error) -> CustodyError {
    CustodyError(format!(
        "could not {action} key file {}: {error}",
        path.display()
    ))
}

#[cfg(unix)]
impl KeyCustody for FileKeyCustody {
    fn load(&self) -> Result<Option<SigningKey>, CustodyError> {
        use std::os::unix::fs::PermissionsExt as _;

        let mut bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(custody_error("read", &self.path, &error)),
        };
        let key = <[u8; 32]>::try_from(bytes.as_slice()).map(|seed| SigningKey::from_bytes(&seed));
        let found = bytes.len();
        bytes.fill(0);
        let Ok(key) = key else {
            return Err(CustodyError(format!(
                "key file {} holds {found} bytes, not a 32-byte key",
                self.path.display()
            )));
        };
        let mode = std::fs::metadata(&self.path)
            .map_err(|error| custody_error("inspect", &self.path, &error))?
            .permissions()
            .mode();
        if mode & 0o077 != 0 {
            std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o600))
                .map_err(|error| custody_error("restrict", &self.path, &error))?;
        }
        Ok(Some(key))
    }

    fn create(&mut self, key: &SigningKey) -> Result<(), CustodyError> {
        use std::io::Write as _;

        crate::store::write_private_file_sync(&self.path, &key.to_bytes(), |file, data| {
            file.write_all(data)
        })
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                CustodyError(format!(
                    "key file {} already exists; resume or abort that setup instead",
                    self.path.display()
                ))
            } else {
                custody_error("write", &self.path, &error)
            }
        })
    }

    fn destroy(&mut self) -> Result<(), CustodyError> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(custody_error("delete", &self.path, &error)),
        }
    }
}

#[cfg(not(unix))]
impl KeyCustody for FileKeyCustody {
    fn load(&self) -> Result<Option<SigningKey>, CustodyError> {
        Err(not_unix(&self.path))
    }

    fn create(&mut self, _key: &SigningKey) -> Result<(), CustodyError> {
        Err(not_unix(&self.path))
    }

    fn destroy(&mut self) -> Result<(), CustodyError> {
        Err(not_unix(&self.path))
    }
}

#[cfg(not(unix))]
fn not_unix(path: &Path) -> CustodyError {
    CustodyError(format!(
        "native ID key custody needs owner-only files; refusing {} on this platform",
        path.display()
    ))
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use id_core::recovery_codes::{RECOVERY_SEED_LEN, RecoverySlot};
    use id_core::setup_ceremony::{
        Begin, CeremonyEntropy, CeremonyStage, GenesisPublisher, PublishError, SetupCeremony,
    };
    use id_core::setup_statement::{AdvisoryDay, CustodyVariant, GenesisArtefacts, verify_setup};
    use std::os::unix::fs::PermissionsExt as _;

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn create_writes_an_owner_only_key_and_load_reads_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut custody = FileKeyCustody::new(dir.path().join("native-key"));
        assert!(custody.load().unwrap().is_none());
        let key = SigningKey::from_bytes(&[7; 32]);
        custody.create(&key).unwrap();
        assert_eq!(mode(custody.path()), 0o600);
        assert_eq!(std::fs::read(custody.path()).unwrap(), key.to_bytes());
        assert_eq!(custody.load().unwrap().unwrap().to_bytes(), key.to_bytes());
        // No temporary file is left beside the key.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn create_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let mut custody = FileKeyCustody::new(dir.path().join("native-key"));
        let first = SigningKey::from_bytes(&[1; 32]);
        custody.create(&first).unwrap();
        let err = custody
            .create(&SigningKey::from_bytes(&[2; 32]))
            .unwrap_err();
        assert!(err.0.contains("already exists"), "{err}");
        assert_eq!(
            custody.load().unwrap().unwrap().to_bytes(),
            first.to_bytes()
        );
    }

    #[test]
    fn load_refuses_a_file_that_is_not_a_key() {
        let dir = tempfile::tempdir().unwrap();
        let custody = FileKeyCustody::new(dir.path().join("native-key"));
        for len in [0usize, 31, 33, 64] {
            std::fs::write(custody.path(), vec![9u8; len]).unwrap();
            let err = custody.load().unwrap_err();
            assert!(err.0.contains(&format!("holds {len} bytes")), "{err}");
        }
    }

    #[test]
    fn load_tightens_a_readable_key_file() {
        let dir = tempfile::tempdir().unwrap();
        let custody = FileKeyCustody::new(dir.path().join("native-key"));
        std::fs::write(custody.path(), [3u8; 32]).unwrap();
        std::fs::set_permissions(custody.path(), std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(custody.load().unwrap().is_some());
        assert_eq!(mode(custody.path()), 0o600);
    }

    #[test]
    fn destroy_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let mut custody = FileKeyCustody::new(dir.path().join("native-key"));
        custody.create(&SigningKey::from_bytes(&[4; 32])).unwrap();
        custody.destroy().unwrap();
        assert!(!custody.path().exists());
        custody.destroy().unwrap();
        assert!(custody.load().unwrap().is_none());
    }

    #[derive(Debug, Default)]
    struct Journal(Vec<GenesisArtefacts>);

    impl GenesisPublisher for &mut Journal {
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

    struct Fixed;

    impl CeremonyEntropy for Fixed {
        fn key_seed(&mut self) -> [u8; 32] {
            [42; 32]
        }

        fn code_seed(&mut self, slot: RecoverySlot) -> [u8; RECOVERY_SEED_LEN] {
            [slot.index(); RECOVERY_SEED_LEN]
        }

        fn challenge_index(&mut self) -> usize {
            3
        }
    }

    /// The ceremony over a real key file: a fresh setup creates the
    /// file, an interrupted one resumes with it, an abort deletes it.
    #[test]
    fn ceremony_runs_over_the_key_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("native-key");
        let mut journal = Journal::default();

        let Begin::Fresh(mut ceremony) =
            SetupCeremony::begin(FileKeyCustody::new(&path), &mut journal, &mut Fixed).unwrap()
        else {
            panic!("expected a fresh setup");
        };
        assert_eq!(mode(&path), 0o600);
        ceremony.attest_variant(CustodyVariant::B).unwrap();
        drop(ceremony); // interrupted before the codes were shown

        let Begin::Incomplete(incomplete) =
            SetupCeremony::begin(FileKeyCustody::new(&path), &mut journal, &mut Fixed).unwrap()
        else {
            panic!("expected an incomplete setup");
        };
        let mut ceremony = incomplete.resume();
        assert_eq!(ceremony.stage(), CeremonyStage::KeyHeld);
        ceremony.attest_variant(CustodyVariant::B).unwrap();
        let shown = ceremony.show_codes(&mut Fixed).unwrap();
        let code = shown.codes.code(shown.challenge).canonical().to_owned();
        ceremony.prove_transcription(&code).unwrap();
        let identity = ceremony
            .publish(AdvisoryDay::containing(1_796_601_600))
            .unwrap();
        assert_eq!(
            identity,
            SigningKey::from_bytes(&[42; 32]).verifying_key().to_bytes()
        );
        drop(ceremony);

        let record = journal.0.first().unwrap();
        assert!(verify_setup(&record.setup, &record.recovery_set).is_ok());
        assert!(matches!(
            SetupCeremony::begin(FileKeyCustody::new(&path), &mut journal, &mut Fixed).unwrap(),
            Begin::AlreadyCreated { .. }
        ));

        // A second identity's setup, abandoned, leaves no key file.
        let other = dir.path().join("other-key");
        let Begin::Fresh(ceremony) =
            SetupCeremony::begin(FileKeyCustody::new(&other), &mut journal, &mut Fixed).unwrap()
        else {
            panic!("expected a fresh setup");
        };
        ceremony.abort().unwrap();
        assert!(!other.exists());
    }
}
