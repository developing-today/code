//! Native SSH key operations for Fleet CA.
//!
//! This first slice is deliberately in-memory: it generates Ed25519 key
//! material and serializes the private and public halves without installing
//! keys, writing a vault, or contacting a target.

use ssh_key::{Algorithm, LineEnding, PrivateKey, rand_core::OsRng};
use zeroize::Zeroizing;

mod rotation;
pub use rotation::{RotationError, RotationState, SyntheticRotation};

/// Errors returned by SSH key operations.
#[derive(Debug)]
pub enum Error {
    /// The underlying SSH key parser or serializer rejected the input.
    Key(ssh_key::Error),
    /// The target contains bytes that cannot be treated as an authorized-keys file.
    InvalidAuthorizedKeys,
}

impl From<ssh_key::Error> for Error {
    fn from(error: ssh_key::Error) -> Self {
        Self::Key(error)
    }
}

/// A target for a guarded authorized-keys update. This crate supplies no real
/// filesystem or network implementation; callers in this slice use synthetic
/// targets so writes and backups can be checked without touching a host.
pub trait AuthorizedKeysTarget {
    /// Current authorized-keys bytes.
    fn contents(&self) -> &[u8];

    /// Save an exact pre-change copy before the new contents are written.
    fn backup(&mut self, previous: &[u8]);

    /// Replace the current contents with a precomputed merge.
    fn write(&mut self, merged: Vec<u8>);
}

/// Validate and add one OpenSSH public-key line while preserving existing
/// entries. Validation must finish before the target is backed up or written.
pub fn merge_authorized_key<T: AuthorizedKeysTarget>(
    target: &mut T,
    entry: &str,
) -> Result<(), Error> {
    if entry.contains('\r') || entry.contains('\n') {
        return Err(Error::InvalidAuthorizedKeys);
    }
    ssh_key::PublicKey::from_openssh(entry)?;

    let previous = target.contents().to_vec();
    let current = core::str::from_utf8(&previous).map_err(|_| Error::InvalidAuthorizedKeys)?;
    if current.contains('\0') {
        return Err(Error::InvalidAuthorizedKeys);
    }

    // An exact existing line is already the requested state. Do not create a
    // needless backup or rewrite a document whose bytes need no change.
    if current.lines().any(|line| line == entry) {
        return Ok(());
    }

    let mut merged = previous.clone();
    if !merged.is_empty() && !merged.ends_with(b"\n") {
        merged.push(b'\n');
    }
    merged.extend_from_slice(entry.as_bytes());
    merged.push(b'\n');

    // All input checks and merge planning are complete before the first
    // mutation. The target's backup receives the exact prior bytes.
    target.backup(&previous);
    target.write(merged);
    Ok(())
}

/// An in-memory SSH keypair. It is intentionally neither `Clone` nor
/// `Debug`, so callers cannot duplicate it accidentally or format private
/// key material into logs.
pub struct SshKeyPair {
    private: PrivateKey,
}

impl SshKeyPair {
    /// Generate a new Ed25519 keypair from the operating system CSPRNG.
    pub fn generate_ed25519() -> Result<Self, Error> {
        PrivateKey::random(&mut OsRng, Algorithm::Ed25519)
            .map(|private| Self { private })
            .map_err(Error::from)
    }

    /// Parse an OpenSSH private key in memory. Callers choose the input
    /// source; this function does not read or write files.
    pub fn import_openssh(encoded: &str) -> Result<Self, Error> {
        PrivateKey::from_openssh(encoded)
            .map(|private| Self { private })
            .map_err(Error::from)
    }

    /// Export the private key in OpenSSH format. The returned buffer
    /// zeroizes itself when dropped.
    pub fn export_openssh(&self) -> Result<Zeroizing<String>, Error> {
        self.private.to_openssh(LineEnding::LF).map_err(Error::from)
    }

    /// Export the public half in the authorized-keys line format.
    pub fn public_authorized_key(&self) -> Result<String, Error> {
        self.private.public_key().to_openssh().map_err(Error::from)
    }
}

#[cfg(test)]
mod tests {
    use super::{AuthorizedKeysTarget, SshKeyPair, merge_authorized_key};
    use ssh_key::{PrivateKey, PublicKey};

    #[derive(Default)]
    struct SyntheticTarget {
        contents: Vec<u8>,
        backups: Vec<Vec<u8>>,
        writes: usize,
        events: Vec<&'static str>,
    }

    impl AuthorizedKeysTarget for SyntheticTarget {
        fn contents(&self) -> &[u8] {
            &self.contents
        }

        fn backup(&mut self, previous: &[u8]) {
            self.events.push("backup");
            self.backups.push(previous.to_vec());
        }

        fn write(&mut self, merged: Vec<u8>) {
            self.events.push("write");
            self.writes += 1;
            self.contents = merged;
        }
    }

    fn generated_public_key() -> String {
        SshKeyPair::generate_ed25519()
            .expect("generate synthetic Ed25519 key")
            .public_authorized_key()
            .expect("format authorized-keys line")
    }

    #[test]
    fn generated_ed25519_key_round_trips_private_and_public_formats() {
        // Oracle: the ssh-key parser must recover the generated private key,
        // and its derived public key must equal the separately exported line.
        let generated = SshKeyPair::generate_ed25519().expect("generate Ed25519 key");
        let private_text = generated.export_openssh().expect("export private key");
        let parsed_private = PrivateKey::from_openssh(&private_text).expect("parse private key");
        let public_text = generated
            .public_authorized_key()
            .expect("export authorized-keys line");
        let parsed_public = PublicKey::from_openssh(&public_text).expect("parse public key");

        assert_eq!(parsed_private.public_key(), &parsed_public);
        assert!(private_text.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----"));
    }

    #[test]
    fn imported_private_key_exports_the_same_public_half() {
        // Oracle: parser and serializer round-trip through ssh-key itself.
        let original = SshKeyPair::generate_ed25519().expect("generate Ed25519 key");
        let private_text = original.export_openssh().expect("export private key");
        let imported = SshKeyPair::import_openssh(&private_text).expect("import private key");

        assert_eq!(
            original
                .public_authorized_key()
                .expect("original public key"),
            imported
                .public_authorized_key()
                .expect("imported public key")
        );
    }

    #[test]
    fn malformed_entry_is_rejected_before_backup_or_write() {
        // Oracle: the synthetic target's event log must stay empty on invalid input.
        let existing = generated_public_key();
        let mut target = SyntheticTarget {
            contents: format!("{existing}\n").into_bytes(),
            ..SyntheticTarget::default()
        };

        assert!(merge_authorized_key(&mut target, "not an SSH key").is_err());
        assert!(target.events.is_empty());
        assert_eq!(target.writes, 0);
        assert!(target.backups.is_empty());
        assert_eq!(target.contents, format!("{existing}\n").into_bytes());
    }

    #[test]
    fn successful_merge_backs_up_first_and_preserves_unrelated_entries() {
        // Oracle: the synthetic target records backup bytes and mutation order.
        let unrelated = generated_public_key();
        let before = format!("# managed elsewhere\n{unrelated}\n").into_bytes();
        let mut target = SyntheticTarget {
            contents: before.clone(),
            ..SyntheticTarget::default()
        };
        let added = generated_public_key();

        merge_authorized_key(&mut target, &added).expect("merge public key");

        assert_eq!(target.backups, [before.clone()]);
        assert_eq!(target.events, ["backup", "write"]);
        assert_eq!(target.writes, 1);
        assert!(target.contents.starts_with(&before));
        assert!(
            String::from_utf8(target.contents)
                .expect("authorized-keys text")
                .contains(&added)
        );
    }

    #[test]
    fn existing_exact_entry_is_a_no_op() {
        // Oracle: a target already in the requested state has no backup or write.
        let entry = generated_public_key();
        let mut existing = entry.as_bytes().to_vec();
        existing.push(b'\n');
        let mut target = SyntheticTarget {
            contents: existing.clone(),
            ..SyntheticTarget::default()
        };

        merge_authorized_key(&mut target, &entry).expect("existing entry is valid");

        assert!(target.events.is_empty());
        assert_eq!(target.contents, existing);
    }
}
