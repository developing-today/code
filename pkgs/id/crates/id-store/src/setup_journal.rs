//! A durable, directory-backed publisher for native-setup genesis
//! records (#20411; design #5884 §§5, 7, 8).
//!
//! [`DirGenesisPublisher`] is the [`GenesisPublisher`] a single device
//! uses when its genesis is published locally first: one file per
//! identity, `<hex identity>.genesis`, holding the canonical genesis
//! record ([`GenesisArtefacts::to_record_bytes`]).
//!
//! - **Acknowledged means durable.** `publish` returns only after the
//!   record is written, `fsync`ed, published by hard link (which never
//!   replaces an existing file) and, on Unix, the directory is
//!   `fsync`ed. A crash before that leaves no record, so the ceremony
//!   never reports Created for a genesis that is not on disk.
//! - **Only valid geneses are published.** `publish` runs the five
//!   #5884 §8 checks first and refuses anything that fails them.
//! - **One genesis per identity.** Publishing the same record again is
//!   idempotent; a different genesis for an identity that already has
//!   one is refused (#5884 §7 invariant 6).
//! - **A damaged record is an error, not an absence.** `published`
//!   re-verifies what it reads, and reports a record that fails to
//!   decode, fails a check or names another identity as a failure,
//!   never as "not published": that would let a setup start over an
//!   identity that exists.
//!
//! The record is public: it holds commitments and signatures only. The
//! secret key stays in [`crate::setup_custody::FileKeyCustody`].
//!
//! This is local publication. Making a genesis reachable by other
//! devices or services is a separate publisher over the same trait.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use id_core::setup_ceremony::{GenesisPublisher, PublishError};
use id_core::setup_statement::GenesisArtefacts;

/// File extension of a genesis record.
pub const GENESIS_RECORD_EXTENSION: &str = "genesis";

/// Genesis records kept in one directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirGenesisPublisher {
    dir: PathBuf,
}

impl DirGenesisPublisher {
    /// Records under `dir`. The directory is created on first publish.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The directory holding the records.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Where the record for `identity` lives.
    pub fn record_path(&self, identity: &[u8; 32]) -> PathBuf {
        self.dir.join(format!(
            "{}.{GENESIS_RECORD_EXTENSION}",
            hex::encode(identity)
        ))
    }

    fn read(&self, identity: &[u8; 32]) -> Result<Option<Vec<u8>>, PublishError> {
        let path = self.record_path(identity);
        match std::fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(io_error("read", &path, &error)),
        }
    }

    fn write_new(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        static NEXT_TEMP_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let (temp_path, mut file) = loop {
            let id = NEXT_TEMP_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let temp_path = self
                .dir
                .join(format!(".genesis.{}.{id}.tmp", std::process::id()));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp_path)
            {
                Ok(file) => break (temp_path, file),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        };
        let result = file
            .write_all(bytes)
            .and_then(|()| file.sync_all())
            // A hard link publishes atomically and fails rather than
            // replacing a record that appeared in the meantime.
            .and_then(|()| std::fs::hard_link(&temp_path, path));
        drop(file);
        let cleanup = std::fs::remove_file(&temp_path);
        result?;
        if let Err(error) = cleanup {
            tracing::warn!("could not remove temporary genesis file {temp_path:?}: {error}");
        }
        sync_dir(&self.dir)
    }
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
fn sync_dir(_dir: &Path) -> std::io::Result<()> {
    Ok(())
}

fn io_error(action: &str, path: &Path, error: &std::io::Error) -> PublishError {
    PublishError(format!(
        "could not {action} genesis record {}: {error}",
        path.display()
    ))
}

fn decode_verified(
    path: &Path,
    identity: &[u8; 32],
    bytes: &[u8],
) -> Result<GenesisArtefacts, PublishError> {
    let artefacts = GenesisArtefacts::from_record_bytes(bytes).map_err(|error| {
        PublishError(format!(
            "genesis record {} is damaged: {error}",
            path.display()
        ))
    })?;
    let verified = artefacts.verify().map_err(|failure| {
        PublishError(format!(
            "genesis record {} fails verification: {failure}",
            path.display()
        ))
    })?;
    if verified.identity != *identity {
        return Err(PublishError(format!(
            "genesis record {} names another identity",
            path.display()
        )));
    }
    Ok(artefacts)
}

impl GenesisPublisher for DirGenesisPublisher {
    fn published(&self, identity: &[u8; 32]) -> Result<Option<GenesisArtefacts>, PublishError> {
        let Some(bytes) = self.read(identity)? else {
            return Ok(None);
        };
        decode_verified(&self.record_path(identity), identity, &bytes).map(Some)
    }

    fn publish(&mut self, artefacts: &GenesisArtefacts) -> Result<(), PublishError> {
        let verified = artefacts
            .verify()
            .map_err(|failure| PublishError(format!("refusing an invalid genesis: {failure}")))?;
        let identity = verified.identity;
        let path = self.record_path(&identity);
        let bytes = artefacts
            .to_record_bytes()
            .map_err(|error| PublishError(format!("could not encode genesis record: {error}")))?;
        let already = |existing: &[u8]| {
            if existing == bytes.as_slice() {
                Ok(())
            } else {
                Err(PublishError(format!(
                    "identity {} already has a different genesis",
                    hex::encode(identity)
                )))
            }
        };
        if let Some(existing) = self.read(&identity)? {
            return already(&existing);
        }
        match self.write_new(&path, &bytes) {
            Ok(()) => Ok(()),
            // Lost a race: whatever won must be this same record.
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let existing = self.read(&identity)?.unwrap_or_default();
                already(&existing)
            }
            Err(error) => Err(io_error("write", &path, &error)),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use id_core::recovery_codes::GeneratedRecoveryCodes;
    use id_core::setup_statement::{AdvisoryDay, CustodyVariant};

    const DAY: u64 = 1_796_601_600; // 2026-12-07T00:00:00Z

    fn genesis(seed: u8) -> GenesisArtefacts {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let identity = key.verifying_key().to_bytes();
        let codes =
            GeneratedRecoveryCodes::from_entropy(&identity, |slot| [seed ^ slot.index(); 13]);
        GenesisArtefacts::sign(
            &key,
            CustodyVariant::B,
            &codes,
            AdvisoryDay::containing(DAY),
        )
        .unwrap()
    }

    fn identity(artefacts: &GenesisArtefacts) -> [u8; 32] {
        artefacts.setup.statement.identity
    }

    #[test]
    fn publish_then_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut publisher = DirGenesisPublisher::new(dir.path().join("genesis"));
        let artefacts = genesis(5);
        assert!(
            publisher
                .published(&identity(&artefacts))
                .unwrap()
                .is_none()
        );
        publisher.publish(&artefacts).unwrap();
        assert_eq!(
            publisher.published(&identity(&artefacts)).unwrap(),
            Some(artefacts.clone())
        );
        let path = publisher.record_path(&identity(&artefacts));
        assert_eq!(
            std::fs::read(&path).unwrap(),
            artefacts.to_record_bytes().unwrap()
        );
        // Only the record is left in the directory.
        assert_eq!(std::fs::read_dir(publisher.dir()).unwrap().count(), 1);
    }

    #[test]
    fn republishing_the_same_genesis_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let mut publisher = DirGenesisPublisher::new(dir.path());
        let artefacts = genesis(5);
        publisher.publish(&artefacts).unwrap();
        publisher.publish(&artefacts).unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_second_genesis_for_an_identity_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut publisher = DirGenesisPublisher::new(dir.path());
        let first = genesis(5);
        publisher.publish(&first).unwrap();
        let key = SigningKey::from_bytes(&[5; 32]);
        let other_codes = GeneratedRecoveryCodes::from_entropy(&identity(&first), |slot| {
            [0xa0 ^ slot.index(); 13]
        });
        let second = GenesisArtefacts::sign(
            &key,
            CustodyVariant::C,
            &other_codes,
            AdvisoryDay::containing(DAY),
        )
        .unwrap();
        let err = publisher.publish(&second).unwrap_err();
        assert!(err.0.contains("already has a different genesis"), "{err}");
        assert_eq!(publisher.published(&identity(&first)).unwrap(), Some(first));
    }

    #[test]
    fn an_invalid_genesis_is_never_written() {
        let dir = tempfile::tempdir().unwrap();
        let mut publisher = DirGenesisPublisher::new(dir.path().join("genesis"));
        let mut artefacts = genesis(5);
        artefacts.setup.signature[0] ^= 1;
        let err = publisher.publish(&artefacts).unwrap_err();
        assert!(err.0.contains("invalid genesis"), "{err}");
        assert!(!publisher.dir().exists());
    }

    #[test]
    fn a_damaged_record_is_an_error_not_an_absence() {
        let dir = tempfile::tempdir().unwrap();
        let mut publisher = DirGenesisPublisher::new(dir.path());
        let artefacts = genesis(5);
        let id = identity(&artefacts);
        publisher.publish(&artefacts).unwrap();
        let path = publisher.record_path(&id);

        // Truncated.
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
        let err = publisher.published(&id).unwrap_err();
        assert!(err.0.contains("damaged"), "{err}");

        // Well-formed but tampered: a flipped set signature.
        let mut tampered = artefacts.clone();
        tampered.recovery_set.signature[0] ^= 1;
        std::fs::write(&path, tampered.to_record_bytes().unwrap()).unwrap();
        let err = publisher.published(&id).unwrap_err();
        assert!(err.0.contains("fails verification"), "{err}");

        // A valid record for another identity under this one's name.
        std::fs::write(&path, genesis(6).to_record_bytes().unwrap()).unwrap();
        let err = publisher.published(&id).unwrap_err();
        assert!(err.0.contains("another identity"), "{err}");
    }

    /// Fails the first `publish` call, as an interrupted write would.
    struct FailOnce {
        inner: DirGenesisPublisher,
        failed: bool,
    }

    impl GenesisPublisher for FailOnce {
        fn published(&self, identity: &[u8; 32]) -> Result<Option<GenesisArtefacts>, PublishError> {
            self.inner.published(identity)
        }

        fn publish(&mut self, artefacts: &GenesisArtefacts) -> Result<(), PublishError> {
            if !self.failed {
                self.failed = true;
                return Err(PublishError("injected failure".to_owned()));
            }
            self.inner.publish(artefacts)
        }
    }

    struct Fixed;

    impl id_core::setup_ceremony::CeremonyEntropy for Fixed {
        fn key_seed(&mut self) -> [u8; 32] {
            [42; 32]
        }

        fn code_seed(
            &mut self,
            slot: id_core::recovery_codes::RecoverySlot,
        ) -> [u8; id_core::recovery_codes::RECOVERY_SEED_LEN] {
            [slot.index(); id_core::recovery_codes::RECOVERY_SEED_LEN]
        }

        fn challenge_index(&mut self) -> usize {
            7
        }
    }

    /// The whole ceremony over the real key file and the real journal:
    /// a failed publication is not Created and leaves no record, the
    /// retry publishes, and a later start finds the identity created.
    #[cfg(unix)]
    #[test]
    fn ceremony_publishes_to_the_journal() {
        use crate::setup_custody::FileKeyCustody;
        use id_core::setup_ceremony::{Begin, CeremonyError, CeremonyStage, SetupCeremony};

        let dir = tempfile::tempdir().unwrap();
        let key_path = dir.path().join("native-key");
        let journal = DirGenesisPublisher::new(dir.path().join("genesis"));
        let publisher = FailOnce {
            inner: journal.clone(),
            failed: false,
        };

        let Begin::Fresh(mut ceremony) =
            SetupCeremony::begin(FileKeyCustody::new(&key_path), publisher, &mut Fixed).unwrap()
        else {
            panic!("expected a fresh setup");
        };
        ceremony.attest_variant(CustodyVariant::B).unwrap();
        let shown = ceremony.show_codes(&mut Fixed).unwrap();
        let code = shown.codes.code(shown.challenge).canonical().to_owned();
        ceremony.prove_transcription(&code).unwrap();

        let day = AdvisoryDay::containing(DAY);
        assert!(matches!(
            ceremony.publish(day),
            Err(CeremonyError::Publish(_))
        ));
        assert_eq!(ceremony.stage(), CeremonyStage::Signed);
        assert!(ceremony.created().is_none());
        let identity = SigningKey::from_bytes(&[42; 32]).verifying_key().to_bytes();
        assert!(journal.published(&identity).unwrap().is_none());

        assert_eq!(ceremony.publish(day).unwrap(), identity);
        assert_eq!(ceremony.created(), Some(identity));
        let record = journal.published(&identity).unwrap().unwrap();
        assert_eq!(record.verify().unwrap().identity, identity);
        drop(ceremony);

        assert!(matches!(
            SetupCeremony::begin(FileKeyCustody::new(&key_path), journal, &mut Fixed).unwrap(),
            Begin::AlreadyCreated { identity: found } if found == identity
        ));
    }
}
