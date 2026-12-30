//! One authenticated client session against a test world.
//!
//! The session is deliberately transport-free: the test world issues a
//! 32-byte challenge, the client signs it with its Ed25519 identity key,
//! and the world verifies the signature against the client's public key.
//! No world is hosted, no listener is opened, and no server/runtime
//! dependency (`wasmtime`, `axum`, `russh`) is involved — which is the
//! property the Android dependency boundary needs.

use std::fmt::Write as _;

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};

/// Required byte length for a client authentication challenge.
pub const CHALLENGE_LEN: usize = 32;

/// Errors from the client-only authenticated session.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// The signature did not verify against the client's public key.
    #[error("session signature did not verify")]
    BadSignature,
    /// The challenge is not the expected 32 bytes.
    #[error("challenge must be exactly 32 bytes")]
    BadChallenge,
}

/// A client-side Ed25519 identity (hardware backing arrives in slice 2;
///
/// here the key is held in memory).
#[derive(Debug)]
pub struct ClientIdentity {
    signing: SigningKey,
}

impl ClientIdentity {
    /// Generate a fresh random identity.
    #[must_use]
    pub fn generate() -> Self {
        Self {
            signing: SigningKey::generate(&mut rand::rng()),
        }
    }

    /// Reconstruct a deterministic client identity from a 32-byte Ed25519 seed.
    #[must_use]
    pub fn from_seed(seed: [u8; 32]) -> Self {
        Self {
            signing: SigningKey::from_bytes(&seed),
        }
    }

    /// The public half the world pins for this client.
    #[must_use]
    pub fn verifying_key(&self) -> VerifyingKey {
        self.signing.verifying_key()
    }

    /// Return the 32-byte raw Ed25519 public key for FFI/keystore persistence.
    #[must_use]
    pub fn public_key_bytes(&self) -> [u8; 32] {
        self.signing.verifying_key().to_bytes()
    }

    /// Return the 64-character lowercase hex representation of the public key.
    #[must_use]
    pub fn public_key_hex(&self) -> String {
        let bytes = self.public_key_bytes();
        let mut out = String::with_capacity(64);
        for byte in bytes {
            let _ = write!(out, "{byte:02x}");
        }
        out
    }

    /// Sign a 32-byte server challenge.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError::BadChallenge`] when the challenge is not
    /// exactly [`CHALLENGE_LEN`] bytes.
    pub fn sign_challenge(&self, challenge: &[u8]) -> Result<Signature, SessionError> {
        if challenge.len() != CHALLENGE_LEN {
            return Err(SessionError::BadChallenge);
        }
        Ok(self.signing.sign(challenge))
    }

    /// Verify a signature over a 32-byte challenge against this identity's own public key.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError::BadChallenge`] when `challenge.len() != CHALLENGE_LEN`,
    /// or [`SessionError::BadSignature`] when verification fails.
    pub fn verify_own_signature(
        &self,
        challenge: &[u8],
        signature: &Signature,
    ) -> Result<(), SessionError> {
        if challenge.len() != CHALLENGE_LEN {
            return Err(SessionError::BadChallenge);
        }
        self.verifying_key()
            .verify(challenge, signature)
            .map_err(|_| SessionError::BadSignature)
    }
}

/// An in-memory test world: it issues challenges and verifies sessions.
///
/// This is the slice-1 stand-in for "a test world" in the acceptance
/// criteria — no hosting, no drive, no presence, just the auth gate the
/// later shell will build on.
#[derive(Debug)]
pub struct TestWorld {
    challenge: [u8; 32],
}

impl TestWorld {
    /// Create a test world with a fresh random challenge.
    #[must_use]
    pub fn new() -> Self {
        use rand::Rng as _;
        let mut challenge = [0_u8; CHALLENGE_LEN];
        rand::rng().fill_bytes(&mut challenge);
        Self { challenge }
    }

    /// Create a test world with a caller-supplied deterministic 32-byte challenge.
    #[must_use]
    pub const fn with_challenge(challenge: [u8; CHALLENGE_LEN]) -> Self {
        Self { challenge }
    }

    /// The current challenge the client must sign.
    #[must_use]
    pub const fn challenge(&self) -> &[u8; CHALLENGE_LEN] {
        &self.challenge
    }

    /// Issue a fresh random challenge, invalidating signatures over the previous challenge.
    pub fn rotate_challenge(&mut self) -> [u8; CHALLENGE_LEN] {
        use rand::Rng as _;
        rand::rng().fill_bytes(&mut self.challenge);
        self.challenge
    }

    /// Verify one authenticated client session.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError::BadSignature`] when the signature does not
    /// verify against `client_key`.
    pub fn verify_session(
        &self,
        client_key: &VerifyingKey,
        signature: &Signature,
    ) -> Result<(), SessionError> {
        client_key
            .verify(&self.challenge, signature)
            .map_err(|_| SessionError::BadSignature)
    }

    /// Verify an authenticated session using raw Ed25519 public key and signature bytes.
    ///
    /// Useful across Android/FFI boundaries where keys and signatures cross as fixed byte arrays.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError::BadSignature`] when the public key bytes are invalid
    /// or the signature does not verify against the current challenge.
    pub fn verify_session_bytes(
        &self,
        public_key_bytes: &[u8; 32],
        signature_bytes: &[u8; 64],
    ) -> Result<(), SessionError> {
        let client_key =
            VerifyingKey::from_bytes(public_key_bytes).map_err(|_| SessionError::BadSignature)?;
        let signature = Signature::from_bytes(signature_bytes);
        self.verify_session(&client_key, &signature)
    }
}

impl Default for TestWorld {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn test_roundtrip_verifies() {
        let client = ClientIdentity::generate();
        let world = TestWorld::new();
        let sig = client.sign_challenge(world.challenge()).unwrap();
        world.verify_session(&client.verifying_key(), &sig).unwrap();
    }

    #[test]
    fn test_wrong_key_rejected() {
        let client = ClientIdentity::generate();
        let other = ClientIdentity::generate();
        let world = TestWorld::new();
        let sig = client.sign_challenge(world.challenge()).unwrap();
        let err = world
            .verify_session(&other.verifying_key(), &sig)
            .unwrap_err();
        assert!(matches!(err, SessionError::BadSignature));
    }

    #[test]
    fn test_bad_challenge_length_rejected() {
        let client = ClientIdentity::generate();
        let err = client.sign_challenge(&[0_u8; 7]).unwrap_err();
        assert!(matches!(err, SessionError::BadChallenge));
    }

    #[test]
    fn test_deterministic_seed_encoding_and_raw_byte_verification() {
        let a = ClientIdentity::from_seed([0x2a; 32]);
        let b = ClientIdentity::from_seed([0x2a; 32]);
        assert_eq!(a.public_key_bytes(), b.public_key_bytes());
        let hex = a.public_key_hex();
        assert_eq!(hex.len(), 64);
        assert!(
            hex.bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );

        let world = TestWorld::with_challenge([0x5c; CHALLENGE_LEN]);
        let sig = a.sign_challenge(world.challenge()).unwrap();
        a.verify_own_signature(world.challenge(), &sig).unwrap();
        assert!(matches!(
            a.verify_own_signature(&[0_u8; 4], &sig),
            Err(SessionError::BadChallenge)
        ));

        let sig_bytes = sig.to_bytes();
        world
            .verify_session_bytes(&a.public_key_bytes(), &sig_bytes)
            .unwrap();
        let mut tampered = sig_bytes;
        tampered[0] ^= 0xff;
        assert!(matches!(
            world.verify_session_bytes(&a.public_key_bytes(), &tampered),
            Err(SessionError::BadSignature)
        ));
    }

    #[test]
    fn test_rotate_challenge_invalidates_stale_signature() {
        let client = ClientIdentity::from_seed([0x11; 32]);
        let mut world = TestWorld::with_challenge([0x01; CHALLENGE_LEN]);
        let old_sig = client.sign_challenge(world.challenge()).unwrap();
        world
            .verify_session(&client.verifying_key(), &old_sig)
            .unwrap();

        let next = world.rotate_challenge();
        assert_eq!(&next, world.challenge());
        assert_ne!(next, [0x01; CHALLENGE_LEN]);
        assert!(matches!(
            world.verify_session(&client.verifying_key(), &old_sig),
            Err(SessionError::BadSignature)
        ));

        let new_sig = client.sign_challenge(&next).unwrap();
        world
            .verify_session(&client.verifying_key(), &new_sig)
            .unwrap();
    }
}
