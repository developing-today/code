//! Native iroh identity adapter for Fleet's credentials domain.
//!
//! This first slice is an in-memory API only. It does not write a
//! production identity, convert to X.509 or SSH, or mutate an endpoint.

use std::fmt;
use zeroize::Zeroizing;

/// A native iroh secret key and its derived endpoint identity.
pub struct IrohIdentity {
    secret: iroh::SecretKey,
}

/// Invalid input to the native iroh identity adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IrohIdentityError {
    /// A secret key must contain exactly 32 bytes.
    InvalidSecretLength(usize),
}

impl fmt::Display for IrohIdentityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSecretLength(length) => {
                write!(f, "iroh secret key must be 32 bytes, got {length}")
            }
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

    /// Export the secret bytes for an explicitly authorized private sink.
    pub fn export_secret(&self) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(self.secret.to_bytes())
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
        assert_eq!(*exported, secret);

        let native = iroh::SecretKey::from_bytes(&secret);
        assert_eq!(identity.endpoint_id(), native.public());

        let signature = identity.sign(MESSAGE);
        assert!(native.public().verify(MESSAGE, &signature).is_ok());
        assert!(identity.verify(MESSAGE, &signature));
        assert!(!identity.verify(b"different message", &signature));

        let generated = IrohIdentity::generate();
        let generated_secret = generated.export_secret();
        let generated_native = iroh::SecretKey::from_bytes(&generated_secret);
        assert_eq!(generated.endpoint_id(), generated_native.public());
        let generated_round_trip =
            IrohIdentity::from_secret_bytes(&*generated_secret).expect("generated key parses");
        assert_eq!(generated.endpoint_id(), generated_round_trip.endpoint_id());
    }

    #[test]
    fn parser_rejects_wrong_secret_length() {
        assert!(IrohIdentity::from_secret_bytes(&[0; 31]).is_err());
        assert!(IrohIdentity::from_secret_bytes(&[0; 33]).is_err());
    }

    proptest! {
        /// Oracle: iroh 1.6.0's SecretKey byte, public-key, and signature APIs.
        #[test]
        fn every_secret_round_trips_through_native_iroh(secret in any::<[u8; 32]>()) {
            let identity = IrohIdentity::from_secret_bytes(&secret).expect("32-byte seed");
            let native = iroh::SecretKey::from_bytes(&secret);
            prop_assert_eq!(*identity.export_secret(), secret);
            prop_assert_eq!(identity.endpoint_id(), native.public());

            let signature = identity.sign(MESSAGE);
            prop_assert!(native.public().verify(MESSAGE, &signature).is_ok());
            prop_assert!(identity.verify(MESSAGE, &signature));
            prop_assert!(!identity.verify(b"different message", &signature));
        }
    }
}
