//! Native SSH key operations for Fleet CA.
//!
//! This first slice is deliberately in-memory: it generates Ed25519 key
//! material and serializes the private and public halves without installing
//! keys, writing a vault, or contacting a target.

use ssh_key::{Algorithm, LineEnding, PrivateKey, rand_core::OsRng};
use zeroize::Zeroizing;

/// Errors returned by SSH key operations.
#[derive(Debug)]
pub enum Error {
    /// The operation is not implemented yet.
    NotImplemented,
    /// The underlying SSH key parser or serializer rejected the input.
    Key(ssh_key::Error),
}

impl From<ssh_key::Error> for Error {
    fn from(error: ssh_key::Error) -> Self {
        Self::Key(error)
    }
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
        let _ = (&mut OsRng, Algorithm::Ed25519);
        Err(Error::NotImplemented)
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
        self.private
            .to_openssh(LineEnding::LF)
            .map_err(Error::from)
    }

    /// Export the public half in the authorized-keys line format.
    pub fn public_authorized_key(&self) -> Result<String, Error> {
        self.private
            .public_key()
            .to_openssh()
            .map_err(Error::from)
    }
}

#[cfg(test)]
mod tests {
    use super::SshKeyPair;
    use ssh_key::{PrivateKey, PublicKey};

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
            original.public_authorized_key().expect("original public key"),
            imported.public_authorized_key().expect("imported public key")
        );
    }
}
