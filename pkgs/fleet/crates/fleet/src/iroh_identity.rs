//! Native iroh identity adapter for Fleet's credentials domain.
//!
//! This first slice is an in-memory API only. It does not write a
//! production identity, convert to X.509 or SSH, or mutate an endpoint.

use std::fmt;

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
        todo!("implement the native iroh identity round trip")
    }

    /// Parse the official 32-byte iroh secret-key representation.
    pub fn from_secret_bytes(bytes: &[u8]) -> Result<Self, IrohIdentityError> {
        let _ = bytes;
        todo!("implement the native iroh identity round trip")
    }

    /// Export the secret bytes for an explicitly authorized private sink.
    pub fn export_secret(&self) -> [u8; 32] {
        let _ = &self.secret;
        todo!("implement the native iroh identity round trip")
    }

    /// Return the public endpoint identity derived by iroh.
    pub fn endpoint_id(&self) -> iroh::EndpointId {
        let _ = &self.secret;
        todo!("implement the native iroh identity round trip")
    }

    /// Sign a message using iroh's native signature type.
    pub fn sign(&self, message: &[u8]) -> iroh::Signature {
        let _ = (&self.secret, message);
        todo!("implement the native iroh identity round trip")
    }

    /// Verify a message against this identity's public endpoint key.
    pub fn verify(&self, message: &[u8], signature: &iroh::Signature) -> bool {
        let _ = (&self.secret, message, signature);
        todo!("implement the native iroh identity round trip")
    }
}

#[cfg(test)]
mod tests {
    use super::IrohIdentity;

    const MESSAGE: &[u8] = b"fleet iroh identity adapter test vector";

    /// Oracle: iroh 1.6.0's native SecretKey and EndpointId operations.
    #[test]
    fn native_identity_generate_parse_export_sign_and_verify_round_trip() {
        let secret: [u8; 32] = std::array::from_fn(|index| index as u8);
        let identity = IrohIdentity::from_secret_bytes(&secret).expect("valid secret key");
        let exported = identity.export_secret();
        assert_eq!(exported, secret);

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
    }

    #[test]
    fn parser_rejects_wrong_secret_length() {
        assert!(IrohIdentity::from_secret_bytes(&[0; 31]).is_err());
        assert!(IrohIdentity::from_secret_bytes(&[0; 33]).is_err());
    }
}
