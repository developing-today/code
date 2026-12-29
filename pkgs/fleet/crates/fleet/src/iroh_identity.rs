//! Native iroh identity adapter for Fleet's credentials domain.
//!
//! This library slice writes only to explicit, separate secret/public paths
//! with restrictive permissions. It does not create a production identity,
//! convert to X.509 or SSH, or mutate an endpoint.

use std::fmt;
use std::io::{self, Write};
use std::path::Path;
use zeroize::Zeroizing;

/// A native iroh secret key and its derived endpoint identity.
pub struct IrohIdentity {
    secret: iroh::SecretKey,
}

impl fmt::Debug for IrohIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IrohIdentity")
            .field("endpoint_id", &self.endpoint_id().to_string())
            .finish_non_exhaustive()
    }
}

/// An explicitly exported iroh secret. Its bytes zeroize on drop and its
/// debug representation is redacted.
pub struct ExportedSecret(Zeroizing<[u8; 32]>);

impl ExportedSecret {
    /// Borrow the private bytes for an explicitly authorized sink.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for ExportedSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ExportedSecret(..)")
    }
}

/// Invalid input to the native iroh identity adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IrohIdentityError {
    /// A secret key must contain exactly 32 bytes.
    InvalidSecretLength(usize),
    /// The native iroh secret-key string could not be parsed.
    InvalidSecretEncoding,
}

impl fmt::Display for IrohIdentityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSecretLength(length) => {
                write!(f, "iroh secret key must be 32 bytes, got {length}")
            }
            Self::InvalidSecretEncoding => f.write_str("invalid iroh secret-key encoding"),
        }
    }
}

impl std::error::Error for IrohIdentityError {}

impl IrohIdentity {
    /// Generate a native iroh key using iroh's operating-system-backed RNG.
    pub fn generate() -> Self {
        Self {
            secret: iroh::SecretKey::generate(),
        }
    }

    /// Parse the official 32-byte iroh secret-key representation.
    pub fn from_secret_bytes(bytes: &[u8]) -> Result<Self, IrohIdentityError> {
        let bytes: &[u8; 32] = bytes
            .try_into()
            .map_err(|_| IrohIdentityError::InvalidSecretLength(bytes.len()))?;
        Ok(Self {
            secret: iroh::SecretKey::from_bytes(bytes),
        })
    }

    /// Parse the native iroh secret-key string format.
    pub fn from_secret_string(value: &str) -> Result<Self, IrohIdentityError> {
        if value.is_empty() || value.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(IrohIdentityError::InvalidSecretEncoding);
        }
        value
            .parse::<iroh::SecretKey>()
            .map(|secret| Self { secret })
            .map_err(|_| IrohIdentityError::InvalidSecretEncoding)
    }

    /// Export the secret bytes for an explicitly authorized private sink.
    pub fn export_secret(&self) -> ExportedSecret {
        ExportedSecret(Zeroizing::new(self.secret.to_bytes()))
    }

    /// Return the public endpoint identity derived by iroh.
    pub fn endpoint_id(&self) -> iroh::EndpointId {
        self.secret.public()
    }

    /// Sign a message using iroh's native signature type.
    pub fn sign(&self, message: &[u8]) -> iroh::Signature {
        self.secret.sign(message)
    }

    /// Verify a message against this identity's public endpoint key.
    pub fn verify(&self, message: &[u8], signature: &iroh::Signature) -> bool {
        self.endpoint_id().verify(message, signature).is_ok()
    }

    /// Write the native secret bytes and public EndpointId to distinct files.
    /// Existing paths are never overwritten. On Unix, the private file is
    /// created as 0600 and the public half as 0644. Other platforms return
    /// `Unsupported` until a platform-specific private-file ACL is available.
    #[cfg(unix)]
    pub fn write_files(&self, secret_path: &Path, public_path: &Path) -> io::Result<()> {
        use std::fs::{self, OpenOptions, Permissions};
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

        if secret_path.as_os_str().is_empty() || public_path.as_os_str().is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "iroh output paths must not be empty",
            ));
        }
        if secret_path == public_path {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "iroh secret and public output paths must differ",
            ));
        }

        let mut secret_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(secret_path)?;
        let mut public_file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(public_path)
        {
            Ok(file) => file,
            Err(error) => {
                let _ = fs::remove_file(secret_path);
                return Err(error);
            }
        };

        let secret = self.export_secret();
        let public = self.endpoint_id().to_string();
        let write_result = secret_file
            .write_all(secret.as_bytes())
            .and_then(|()| secret_file.sync_all())
            .and_then(|()| public_file.write_all(public.as_bytes()))
            .and_then(|()| public_file.sync_all())
            .and_then(|()| {
                secret_file.set_permissions(Permissions::from_mode(0o600))?;
                public_file.set_permissions(Permissions::from_mode(0o644))
            });
        if let Err(error) = write_result {
            let _ = fs::remove_file(secret_path);
            let _ = fs::remove_file(public_path);
            return Err(error);
        }
        Ok(())
    }

    /// File output is not offered where the adapter cannot enforce the
    /// platform's private-file access control.
    #[cfg(not(unix))]
    pub fn write_files(&self, _secret_path: &Path, _public_path: &Path) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "iroh file output requires Unix file permission support",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::IrohIdentity;
    use proptest::prelude::*;

    const MESSAGE: &[u8] = b"fleet iroh identity adapter test vector";

    /// Oracle: iroh 1.6.0's native SecretKey and EndpointId operations.
    #[test]
    fn native_identity_generate_parse_export_sign_and_verify_round_trip() {
        let secret: [u8; 32] = std::array::from_fn(|index| index as u8);
        let identity = IrohIdentity::from_secret_bytes(&secret).expect("valid secret key");
        let exported = identity.export_secret();
        assert_eq!(*exported.as_bytes(), secret);
        assert_eq!(format!("{exported:?}"), "ExportedSecret(..)");

        let native = iroh::SecretKey::from_bytes(&secret);
        assert_eq!(identity.endpoint_id(), native.public());
        let signature = identity.sign(MESSAGE);
        assert!(native.public().verify(MESSAGE, &signature).is_ok());
        assert!(identity.verify(MESSAGE, &signature));
        assert!(!identity.verify(b"different message", &signature));

        let generated = IrohIdentity::generate();
        let generated_secret = generated.export_secret();
        let generated_native = iroh::SecretKey::from_bytes(generated_secret.as_bytes());
        assert_eq!(generated.endpoint_id(), generated_native.public());
        let generated_round_trip = IrohIdentity::from_secret_bytes(generated_secret.as_bytes())
            .expect("generated key parses");
        assert_eq!(generated.endpoint_id(), generated_round_trip.endpoint_id());
    }

    #[test]
    fn parser_rejects_wrong_secret_length() {
        assert!(IrohIdentity::from_secret_bytes(&[0; 31]).is_err());
        assert!(IrohIdentity::from_secret_bytes(&[0; 33]).is_err());
        assert!(IrohIdentity::from_secret_string("not-an-iroh-secret").is_err());

        // Oracle: iroh 1.6.0 parses a lowercase-hex encoding of 32 bytes.
        let parsed = IrohIdentity::from_secret_string(&"00".repeat(32)).expect("native text");
        assert_eq!(*parsed.export_secret().as_bytes(), [0; 32]);
    }

    #[cfg(unix)]
    #[test]
    fn file_outputs_keep_secret_private_and_public_half_separate() {
        use std::os::unix::fs::PermissionsExt;

        let secret: [u8; 32] = std::array::from_fn(|index| index as u8);
        let identity = IrohIdentity::from_secret_bytes(&secret).expect("valid secret");
        let dir = std::env::temp_dir().join(format!(
            "fleet-iroh-identity-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir(&dir).expect("unique test directory");
        let secret_path = dir.join("identity.secret");
        let public_path = dir.join("identity.endpoint-id");

        identity
            .write_files(&secret_path, &public_path)
            .expect("write separate key halves");
        assert_eq!(
            std::fs::read(&secret_path)
                .expect("secret bytes")
                .as_slice(),
            &secret[..]
        );
        let public = std::fs::read_to_string(&public_path).expect("public endpoint id");
        assert_eq!(public, identity.endpoint_id().to_string());
        assert_eq!(
            std::fs::metadata(&secret_path)
                .expect("secret metadata")
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::metadata(&public_path)
                .expect("public metadata")
                .permissions()
                .mode()
                & 0o777,
            0o644
        );
        std::fs::remove_dir_all(&dir).expect("clean up test files");
    }

    #[test]
    fn debug_representation_redacts_secret_and_parser_rejects_whitespace() {
        let secret: [u8; 32] = std::array::from_fn(|index| (index as u8).wrapping_add(1));
        let identity = IrohIdentity::from_secret_bytes(&secret).expect("valid secret");
        let rendered = format!("{identity:?}");
        assert!(rendered.contains(&identity.endpoint_id().to_string()));
        assert!(!rendered.contains("01020304"));
        let padded = format!(" {}\n", "00".repeat(32));
        assert!(IrohIdentity::from_secret_string(&padded).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn write_files_rejects_same_path_and_never_overwrites_existing() {
        let secret: [u8; 32] = std::array::from_fn(|index| index as u8);
        let identity = IrohIdentity::from_secret_bytes(&secret).expect("valid secret");
        let dir = std::env::temp_dir().join(format!(
            "fleet-iroh-no-overwrite-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir(&dir).expect("unique test directory");
        let secret_path = dir.join("identity.secret");
        let public_path = dir.join("identity.endpoint-id");

        let same_err = identity
            .write_files(&secret_path, &secret_path)
            .expect_err("identical paths must fail");
        assert_eq!(same_err.kind(), std::io::ErrorKind::InvalidInput);

        identity
            .write_files(&secret_path, &public_path)
            .expect("first write succeeds");
        let dup_err = identity
            .write_files(&secret_path, &public_path)
            .expect_err("second write must fail without overwriting");
        assert_eq!(dup_err.kind(), std::io::ErrorKind::AlreadyExists);
        std::fs::remove_dir_all(&dir).expect("clean up test files");
    }

    proptest! {
        /// Oracle: iroh 1.6.0's SecretKey byte, public-key, and signature APIs.
        #[test]
        fn every_secret_round_trips_through_native_iroh(secret in any::<[u8; 32]>()) {
            let identity = IrohIdentity::from_secret_bytes(&secret).expect("32-byte seed");
            let native = iroh::SecretKey::from_bytes(&secret);
            prop_assert_eq!(*identity.export_secret().as_bytes(), secret);
            prop_assert_eq!(identity.endpoint_id(), native.public());

            let signature = identity.sign(MESSAGE);
            prop_assert!(native.public().verify(MESSAGE, &signature).is_ok());
            prop_assert!(identity.verify(MESSAGE, &signature));
            prop_assert!(!identity.verify(b"different message", &signature));
        }
    }
}
