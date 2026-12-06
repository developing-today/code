//! Shared native setup and generation-1 recovery primitives (#20411).
//!
//! Recovery code derivation follows the settled #5888 vector. The public
//! recovery set contains only SHA-256 commitments to derived Ed25519 public
//! keys; plaintext recovery codes and private seeds stay with the caller.

/// Number of recovery slots in every current recovery set (#5888).
pub const RECOVERY_SLOT_COUNT: usize = 10;

use std::fmt;
use std::str::FromStr;

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use hkdf::Hkdf;
use rand::Rng as _;
use sha2::{Digest, Sha256};
use zeroize::Zeroize;

use crate::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};

/// Domain for recovery-set signatures (#5888).
pub const RECOVERY_SET_DOMAIN: &[u8] = b"id-recovery-set-v1";
/// Domain for the setup statement hash and signature (#5884 §4).
pub const SETUP_DOMAIN: &[u8] = b"id-setup-v1";
/// Ceremony identifier for native genesis setup.
pub const NATIVE_SETUP_CEREMONY: &str = "native-setup-v1";
const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

fn text_fields(bytes: &[u8]) -> Result<Vec<(String, Value)>, CborError> {
    match decode_canonical(bytes)? {
        Value::Map(entries) => entries
            .into_iter()
            .map(|(key, value)| match key {
                Value::Text(name) => Ok((name, value)),
                _ => Err(CborError::InvalidMapKey),
            })
            .collect(),
        _ => Err(CborError::InvalidMapKey),
    }
}

fn take_field(fields: &mut Vec<(String, Value)>, name: &str) -> Option<Value> {
    fields
        .iter()
        .position(|(field, _)| field == name)
        .map(|index| fields.remove(index).1)
}

fn take_bytes<const N: usize>(value: Option<Value>) -> Option<[u8; N]> {
    match value? {
        Value::Bytes(bytes) => bytes.try_into().ok(),
        _ => None,
    }
}

fn take_uint(value: Option<Value>) -> Option<u64> {
    match value? {
        Value::UInt(value) => Some(value),
        _ => None,
    }
}

/// A volatile 100-bit recovery code. Its seed is never serialized or logged.
pub struct RecoveryCode {
    seed_bytes: [u8; 13],
}

impl RecoveryCode {
    /// Generate one 100-bit code from the operating system CSPRNG.
    #[must_use]
    pub fn generate() -> Self {
        let mut seed_bytes = [0; 13];
        rand::rng().fill(&mut seed_bytes);
        seed_bytes[0] &= 0x0f;
        Self { seed_bytes }
    }

    /// Construct from a vector or decoded code seed, rejecting non-100-bit values.
    pub fn from_seed_bytes(seed_bytes: [u8; 13]) -> Result<Self, RecoveryCodeError> {
        if seed_bytes[0] & 0xf0 != 0 {
            return Err(RecoveryCodeError::InvalidSeed);
        }
        Ok(Self { seed_bytes })
    }

    /// Parse canonical or human-entered Crockford code text.
    ///
    /// ASCII case and separators are normalized; ambiguous `I`/`L` and `O`
    /// are folded to `1` and `0`, respectively, as settled in #5888 §3.1.
    pub fn parse(input: &str) -> Result<Self, RecoveryCodeError> {
        let mut symbols = Vec::with_capacity(20);
        for byte in input.bytes() {
            let normalized = match byte {
                b' ' | b'-' => continue,
                b'i' | b'l' | b'I' | b'L' => b'1',
                b'o' | b'O' => b'0',
                b'a'..=b'z' => byte.to_ascii_uppercase(),
                other if other.is_ascii() => other,
                _ => return Err(RecoveryCodeError::InvalidCharacter),
            };
            let value = CROCKFORD
                .iter()
                .position(|symbol| *symbol == normalized)
                .ok_or(RecoveryCodeError::InvalidCharacter)?;
            symbols.push(value as u8);
        }
        if symbols.len() != 20 {
            return Err(RecoveryCodeError::InvalidLength);
        }
        let mut seed_bytes = [0; 13];
        for (index, value) in symbols.into_iter().enumerate() {
            for bit in 0..5 {
                if value & (1 << (4 - bit)) != 0 {
                    let position = 4 + index * 5 + bit;
                    seed_bytes[position / 8] |= 1 << (7 - position % 8);
                }
            }
        }
        Self::from_seed_bytes(seed_bytes)
    }

    /// Derive this slot's Ed25519 private seed. The returned seed is secret
    /// material and should be held only for the recovery operation.
    pub fn derive_key_seed(
        &self,
        identity: &[u8; 32],
        slot: u8,
    ) -> Result<[u8; 32], RecoveryCodeError> {
        derive_recovery_key_seed(identity, &self.seed_bytes, slot)
    }
}

impl fmt::Debug for RecoveryCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RecoveryCode([REDACTED])")
    }
}

impl Drop for RecoveryCode {
    fn drop(&mut self) {
        self.seed_bytes.zeroize();
    }
}

impl fmt::Display for RecoveryCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for index in 0..20 {
            if index > 0 && index % 4 == 0 {
                formatter.write_str("-")?;
            }
            let mut value = 0u8;
            for bit in 0..5 {
                let position = 4 + index * 5 + bit;
                value <<= 1;
                value |= (self.seed_bytes[position / 8] >> (7 - position % 8)) & 1;
            }
            formatter.write_str(
                std::str::from_utf8(&CROCKFORD[usize::from(value)..=usize::from(value)])
                    .map_err(|_| fmt::Error)?,
            )?;
        }
        Ok(())
    }
}

impl FromStr for RecoveryCode {
    type Err = RecoveryCodeError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        Self::parse(input)
    }
}

/// Derive one recovery Ed25519 seed from the code's 100-bit seed.
///
/// Oracle: #5888 §3.2's published deterministic vector. The seed is exactly
/// 13 bytes with the upper four bits clear; `slot` is the zero-based slot.
pub fn derive_recovery_key_seed(
    identity: &[u8; 32],
    seed_bytes: &[u8; 13],
    slot: u8,
) -> Result<[u8; 32], RecoveryCodeError> {
    if seed_bytes[0] & 0xf0 != 0 || usize::from(slot) >= RECOVERY_SLOT_COUNT {
        return Err(RecoveryCodeError::InvalidSeed);
    }
    let mut info = Vec::from(b"id-recovery-key-v1".as_slice());
    info.push(slot);
    let hkdf = Hkdf::<Sha256>::new(Some(identity), seed_bytes);
    let mut output = [0; 32];
    hkdf.expand(&info, &mut output)
        .map_err(|_| RecoveryCodeError::InvalidSeed)?;
    Ok(output)
}

/// SHA-256 commitment to a derived recovery public key (#5888 §3.2).
#[must_use]
pub fn recovery_key_commitment(public_key: &[u8; 32]) -> [u8; 32] {
    Sha256::digest(public_key).into()
}

/// A custody variant selected for native setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustodyVariant {
    /// Service custody, variant (a).
    A,
    /// Device-local custody, variant (b).
    B,
    /// Recovery-code custody, variant (c).
    C,
    /// Delegated pseudo-login ready, variant (d-ready).
    DReady,
}

impl CustodyVariant {
    fn as_str(self) -> &'static str {
        match self {
            Self::A => "a",
            Self::B => "b",
            Self::C => "c",
            Self::DReady => "d-ready",
        }
    }
}

/// Genesis setup statement. `created_at` is advisory Unix-day granularity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupStatement {
    /// The identity's stable 32-byte public identifier.
    pub identity: [u8; 32],
    /// The custody variant chosen for genesis.
    pub custody_variant: CustodyVariant,
    /// SHA-256 digest of the canonical generation-1 recovery set.
    pub recovery_set: [u8; 32],
    /// Genesis has no predecessor. Any value is rejected by `sign`.
    pub prev: Option<[u8; 32]>,
    /// Advisory Unix day number, deliberately coarse to limit fingerprinting.
    pub created_at: u64,
}

impl SetupStatement {
    /// Canonical bytes of the statement body, before its domain-separated hash.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, SetupError> {
        encode_canonical(&Value::Map(vec![
            (Value::Text("version".into()), Value::UInt(1)),
            (
                Value::Text("identity".into()),
                Value::Bytes(self.identity.to_vec()),
            ),
            (
                Value::Text("ceremony".into()),
                Value::Text(NATIVE_SETUP_CEREMONY.into()),
            ),
            (
                Value::Text("custody_variant".into()),
                Value::Text(self.custody_variant.as_str().into()),
            ),
            (
                Value::Text("recovery_set".into()),
                Value::Bytes(self.recovery_set.to_vec()),
            ),
            (
                Value::Text("prev".into()),
                self.prev
                    .map_or(Value::Null, |digest| Value::Bytes(digest.to_vec())),
            ),
            (
                Value::Text("created_at".into()),
                Value::UInt(self.created_at),
            ),
        ]))
        .map_err(SetupError::Encoding)
    }

    /// Decode a canonical statement body, rejecting missing or unknown fields.
    pub fn from_canonical_bytes(bytes: &[u8]) -> Result<Self, SetupError> {
        let mut fields = text_fields(bytes).map_err(SetupError::Encoding)?;
        if fields.len() != 7
            || take_uint(take_field(&mut fields, "version")) != Some(1)
            || take_field(&mut fields, "ceremony")
                != Some(Value::Text(NATIVE_SETUP_CEREMONY.into()))
        {
            return Err(SetupError::MalformedEncoding);
        }
        let identity =
            take_bytes(take_field(&mut fields, "identity")).ok_or(SetupError::MalformedEncoding)?;
        let custody_variant = match take_field(&mut fields, "custody_variant") {
            Some(Value::Text(value)) => match value.as_str() {
                "a" => CustodyVariant::A,
                "b" => CustodyVariant::B,
                "c" => CustodyVariant::C,
                "d-ready" => CustodyVariant::DReady,
                _ => return Err(SetupError::MalformedEncoding),
            },
            _ => return Err(SetupError::MalformedEncoding),
        };
        let recovery_set = take_bytes(take_field(&mut fields, "recovery_set"))
            .ok_or(SetupError::MalformedEncoding)?;
        let prev = match take_field(&mut fields, "prev") {
            Some(Value::Null) => None,
            Some(Value::Bytes(bytes)) => Some(
                bytes
                    .try_into()
                    .map_err(|_| SetupError::MalformedEncoding)?,
            ),
            _ => return Err(SetupError::MalformedEncoding),
        };
        let created_at = take_uint(take_field(&mut fields, "created_at"))
            .ok_or(SetupError::MalformedEncoding)?;
        if !fields.is_empty() {
            return Err(SetupError::MalformedEncoding);
        }
        Ok(Self {
            identity,
            custody_variant,
            recovery_set,
            prev,
            created_at,
        })
    }

    /// Sign this genesis statement with its identity key.
    pub fn sign(&self, key: &SigningKey) -> Result<SignedSetupStatement, SetupError> {
        if self.prev.is_some() || key.verifying_key().to_bytes() != self.identity {
            return Err(SetupError::InvalidGenesis);
        }
        let bytes = self.canonical_bytes()?;
        let mut message = Vec::with_capacity(SETUP_DOMAIN.len() + bytes.len());
        message.extend_from_slice(SETUP_DOMAIN);
        message.extend_from_slice(&bytes);
        let hash: [u8; 32] = Sha256::digest(&message).into();
        let mut signed = Vec::with_capacity(SETUP_DOMAIN.len() + hash.len());
        signed.extend_from_slice(SETUP_DOMAIN);
        signed.extend_from_slice(&hash);
        Ok(SignedSetupStatement {
            statement: self.clone(),
            hash,
            signature: key.sign(&signed).to_bytes(),
        })
    }
}

/// Setup statement and its self-certificate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedSetupStatement {
    /// The signed genesis statement.
    pub statement: SetupStatement,
    /// Domain-separated statement hash.
    pub hash: [u8; 32],
    /// Ed25519 signature over `id-setup-v1 || hash`.
    pub signature: [u8; 64],
}

impl SignedSetupStatement {
    /// Canonical public encoding of the statement, hash and signature.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, SetupError> {
        let statement = self.statement.canonical_bytes()?;
        encode_canonical(&Value::Map(vec![
            (Value::Text("statement".into()), Value::Bytes(statement)),
            (Value::Text("hash".into()), Value::Bytes(self.hash.to_vec())),
            (
                Value::Text("signature".into()),
                Value::Bytes(self.signature.to_vec()),
            ),
        ]))
        .map_err(SetupError::Encoding)
    }

    /// Decode a signed setup object from its canonical public encoding.
    pub fn from_canonical_bytes(bytes: &[u8]) -> Result<Self, SetupError> {
        let mut fields = text_fields(bytes).map_err(SetupError::Encoding)?;
        if fields.len() != 3 {
            return Err(SetupError::MalformedEncoding);
        }
        let statement_bytes = match take_field(&mut fields, "statement") {
            Some(Value::Bytes(bytes)) => bytes,
            _ => return Err(SetupError::MalformedEncoding),
        };
        let statement = SetupStatement::from_canonical_bytes(&statement_bytes)?;
        let hash =
            take_bytes(take_field(&mut fields, "hash")).ok_or(SetupError::MalformedEncoding)?;
        let signature = take_bytes(take_field(&mut fields, "signature"))
            .ok_or(SetupError::MalformedEncoding)?;
        if !fields.is_empty() {
            return Err(SetupError::MalformedEncoding);
        }
        Ok(Self {
            statement,
            hash,
            signature,
        })
    }

    /// Verify genesis, identity binding, hash and domain-separated signature.
    pub fn verify(&self) -> Result<(), SetupError> {
        if self.statement.prev.is_some() {
            return Err(SetupError::InvalidGenesis);
        }
        let bytes = self.statement.canonical_bytes()?;
        let mut message = Vec::with_capacity(SETUP_DOMAIN.len() + bytes.len());
        message.extend_from_slice(SETUP_DOMAIN);
        message.extend_from_slice(&bytes);
        let expected_hash: [u8; 32] = Sha256::digest(&message).into();
        if expected_hash != self.hash {
            return Err(SetupError::HashMismatch);
        }
        let key = VerifyingKey::from_bytes(&self.statement.identity)
            .map_err(|_| SetupError::InvalidIdentity)?;
        let mut signed = Vec::with_capacity(SETUP_DOMAIN.len() + self.hash.len());
        signed.extend_from_slice(SETUP_DOMAIN);
        signed.extend_from_slice(&self.hash);
        key.verify(&signed, &Signature::from_bytes(&self.signature))
            .map_err(|_| SetupError::InvalidSignature)
    }

    /// Verify this statement and the exact generation-1 recovery set it names.
    pub fn verify_recovery_set(&self, recovery_set: &SignedRecoverySet) -> Result<(), SetupError> {
        self.verify()?;
        recovery_set.verify().map_err(SetupError::RecoverySet)?;
        if recovery_set.recovery_set.identity != self.statement.identity
            || recovery_set.recovery_set.set_generation != 1
            || recovery_set.digest().map_err(SetupError::RecoverySet)?
                != self.statement.recovery_set
        {
            return Err(SetupError::RecoverySetMismatch);
        }
        Ok(())
    }
}

/// Signed, commitment-only recovery object from #5888 §3.3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoverySet {
    /// Stable identity identifier, not the rotating recovery key.
    pub identity: [u8; 32],
    /// Monotonic set generation; native setup starts at one.
    pub set_generation: u64,
    /// Exactly ten hashes of derived Ed25519 public keys.
    pub slots: [[u8; 32]; RECOVERY_SLOT_COUNT],
    /// Advisory creation time in Unix seconds.
    pub created_at: u64,
}

impl RecoverySet {
    /// Canonical public bytes of this commitment-only recovery set.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, RecoverySetError> {
        let slots = self
            .slots
            .iter()
            .map(|slot| Value::Bytes(slot.to_vec()))
            .collect();
        encode_canonical(&Value::Map(vec![
            (
                Value::Text("identity".into()),
                Value::Bytes(self.identity.to_vec()),
            ),
            (
                Value::Text("set_generation".into()),
                Value::UInt(self.set_generation),
            ),
            (Value::Text("slots".into()), Value::Array(slots)),
            (
                Value::Text("created_at".into()),
                Value::UInt(self.created_at),
            ),
        ]))
        .map_err(RecoverySetError::Encoding)
    }

    /// Decode a canonical commitment-only recovery set.
    pub fn from_canonical_bytes(bytes: &[u8]) -> Result<Self, RecoverySetError> {
        let mut fields = text_fields(bytes).map_err(RecoverySetError::Encoding)?;
        if fields.len() != 4 {
            return Err(RecoverySetError::MalformedEncoding);
        }
        let identity = take_bytes(take_field(&mut fields, "identity"))
            .ok_or(RecoverySetError::MalformedEncoding)?;
        let set_generation = take_uint(take_field(&mut fields, "set_generation"))
            .ok_or(RecoverySetError::MalformedEncoding)?;
        let slots = match take_field(&mut fields, "slots") {
            Some(Value::Array(slots)) if slots.len() == RECOVERY_SLOT_COUNT => slots
                .into_iter()
                .map(|slot| match slot {
                    Value::Bytes(bytes) => bytes
                        .try_into()
                        .map_err(|_| RecoverySetError::MalformedEncoding),
                    _ => Err(RecoverySetError::MalformedEncoding),
                })
                .collect::<Result<Vec<[u8; 32]>, _>>()?
                .try_into()
                .map_err(|_| RecoverySetError::MalformedEncoding)?,
            _ => return Err(RecoverySetError::MalformedEncoding),
        };
        let created_at = take_uint(take_field(&mut fields, "created_at"))
            .ok_or(RecoverySetError::MalformedEncoding)?;
        if !fields.is_empty() {
            return Err(RecoverySetError::MalformedEncoding);
        }
        Ok(Self {
            identity,
            set_generation,
            slots,
            created_at,
        })
    }

    /// Sign a set with the identity key that it names.
    pub fn sign(&self, key: &SigningKey) -> Result<SignedRecoverySet, RecoverySetError> {
        if self.set_generation == 0 || key.verifying_key().to_bytes() != self.identity {
            return Err(RecoverySetError::InvalidSet);
        }
        let bytes = self.canonical_bytes()?;
        let mut message = Vec::with_capacity(RECOVERY_SET_DOMAIN.len() + bytes.len());
        message.extend_from_slice(RECOVERY_SET_DOMAIN);
        message.extend_from_slice(&bytes);
        Ok(SignedRecoverySet {
            recovery_set: self.clone(),
            signature: key.sign(&message).to_bytes(),
        })
    }
}

/// Recovery set and its identity signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedRecoverySet {
    /// Public recovery set; contains commitments only.
    pub recovery_set: RecoverySet,
    /// Ed25519 signature over `id-recovery-set-v1 || canonical(set)`.
    pub signature: [u8; 64],
}

impl SignedRecoverySet {
    /// Canonical public encoding of the recovery set and its signature.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, RecoverySetError> {
        let body = self.recovery_set.canonical_bytes()?;
        encode_canonical(&Value::Map(vec![
            (Value::Text("recovery_set".into()), Value::Bytes(body)),
            (
                Value::Text("signature".into()),
                Value::Bytes(self.signature.to_vec()),
            ),
        ]))
        .map_err(RecoverySetError::Encoding)
    }

    /// Decode a signed recovery set from its canonical public encoding.
    pub fn from_canonical_bytes(bytes: &[u8]) -> Result<Self, RecoverySetError> {
        let mut fields = text_fields(bytes).map_err(RecoverySetError::Encoding)?;
        if fields.len() != 2 {
            return Err(RecoverySetError::MalformedEncoding);
        }
        let body = match take_field(&mut fields, "recovery_set") {
            Some(Value::Bytes(bytes)) => bytes,
            _ => return Err(RecoverySetError::MalformedEncoding),
        };
        let recovery_set = RecoverySet::from_canonical_bytes(&body)?;
        let signature = take_bytes(take_field(&mut fields, "signature"))
            .ok_or(RecoverySetError::MalformedEncoding)?;
        if !fields.is_empty() {
            return Err(RecoverySetError::MalformedEncoding);
        }
        Ok(Self {
            recovery_set,
            signature,
        })
    }

    /// Canonical set digest referenced by the setup statement.
    pub fn digest(&self) -> Result<[u8; 32], RecoverySetError> {
        Ok(Sha256::digest(self.recovery_set.canonical_bytes()?).into())
    }

    /// Verify identity binding, generation and signature.
    pub fn verify(&self) -> Result<(), RecoverySetError> {
        if self.recovery_set.set_generation == 0 {
            return Err(RecoverySetError::InvalidSet);
        }
        let key = VerifyingKey::from_bytes(&self.recovery_set.identity)
            .map_err(|_| RecoverySetError::InvalidIdentity)?;
        let bytes = self.recovery_set.canonical_bytes()?;
        let mut message = Vec::with_capacity(RECOVERY_SET_DOMAIN.len() + bytes.len());
        message.extend_from_slice(RECOVERY_SET_DOMAIN);
        message.extend_from_slice(&bytes);
        key.verify(&message, &Signature::from_bytes(&self.signature))
            .map_err(|_| RecoverySetError::InvalidSignature)
    }
}

/// Errors while decoding or deriving a recovery code.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecoveryCodeError {
    /// The seed did not encode exactly 100 bits.
    #[error("recovery seed must have exactly 100 bits")]
    InvalidSeed,
    /// The input did not contain exactly twenty Crockford symbols.
    #[error("recovery code must contain exactly 20 symbols")]
    InvalidLength,
    /// A symbol is outside the accepted Crockford alphabet.
    #[error("recovery code contains an invalid character")]
    InvalidCharacter,
}

/// Setup statement validation errors.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SetupError {
    /// Canonical CBOR encoding failed.
    #[error("canonical setup encoding failed: {0}")]
    Encoding(crate::canonical_cbor::CborError),
    /// A statement must be a single genesis object with no predecessor.
    #[error("setup statement is not a valid genesis")]
    InvalidGenesis,
    /// Identity bytes are not a valid Ed25519 public key.
    #[error("invalid setup identity")]
    InvalidIdentity,
    /// The supplied recovery set has an invalid signature or structure.
    #[error("invalid recovery set: {0}")]
    RecoverySet(RecoverySetError),
    /// Setup digest does not match its canonical statement bytes.
    #[error("setup statement hash mismatch")]
    HashMismatch,
    /// Recovery set and setup statement do not form generation-one genesis.
    #[error("recovery set does not match setup genesis commitment")]
    RecoverySetMismatch,
    /// Setup signature is not valid under the bound identity.
    #[error("invalid setup signature")]
    InvalidSignature,
    /// A canonical object had missing, unknown or incorrectly typed fields.
    #[error("malformed setup encoding")]
    MalformedEncoding,
}

/// Recovery-set validation errors.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecoverySetError {
    /// Canonical CBOR encoding failed.
    #[error("canonical recovery set encoding failed: {0}")]
    Encoding(crate::canonical_cbor::CborError),
    /// A set must have a positive generation and signer bound to its identity.
    #[error("invalid recovery set")]
    InvalidSet,
    /// Identity bytes are not a valid Ed25519 public key.
    #[error("invalid recovery identity")]
    InvalidIdentity,
    /// Recovery-set signature is not valid under the bound identity.
    #[error("invalid recovery-set signature")]
    InvalidSignature,
    /// A canonical object had missing, unknown or incorrectly typed fields.
    #[error("malformed recovery-set encoding")]
    MalformedEncoding,
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn from_hex<const N: usize>(hex: &str) -> [u8; N] {
        assert_eq!(hex.len(), N * 2);
        let mut bytes = [0; N];
        for (index, pair) in hex.as_bytes().chunks_exact(2).enumerate() {
            let digit = |byte: u8| match byte {
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                _ => panic!("invalid test vector hex"),
            };
            bytes[index] = (digit(pair[0]) << 4) | digit(pair[1]);
        }
        bytes
    }

    #[test]
    fn native_setup_recovery_seed_matches_the_published_vector() {
        // Oracle: #5888 §3.2, which fixes the complete 100-bit-code to
        // recovery-seed derivation and published Ed25519 public key.
        let identity =
            from_hex::<32>("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f");
        let seed = from_hex::<13>("000102030405060708090a0b0c");
        let actual = derive_recovery_key_seed(&identity, &seed, 0).unwrap();
        assert_eq!(
            actual,
            from_hex::<32>("ff8bb0c3394081cb029d87da441dd3f444ea6e508e6d6c8d1d175a11e210f99a")
        );
        let recovery_public = SigningKey::from_bytes(&actual).verifying_key().to_bytes();
        assert_eq!(
            recovery_public,
            from_hex::<32>("bf84a3db9047871d529efc602dfef543cf0a620fd3bc0fe944f5fe447b2f513f")
        );
        assert_eq!(
            recovery_key_commitment(&recovery_public),
            from_hex::<32>("1177777cf67e33ed69e0746c5569f0a8638d3e4ac661bffc225889c7f8407163")
        );
    }

    #[test]
    fn native_setup_recovery_code_matches_and_normalizes_the_published_vector() {
        // Oracle: #5888 §3.1 and §3.2; formatting and normalization must
        // preserve exactly the 100 bits used by the published derivation.
        let code =
            RecoveryCode::from_seed_bytes(from_hex::<13>("000102030405060708090a0b0c")).unwrap();
        assert_eq!(code.to_string(), "0082-0C20-A1G7-104G-M2RC");
        let parsed = RecoveryCode::parse("0o82 c20-a1g7-104g-m2rc").unwrap();
        assert_eq!(parsed.to_string(), "0082-0C20-A1G7-104G-M2RC");
    }

    proptest! {
        #[test]
        fn native_setup_recovery_code_round_trips_all_100_bit_seeds(mut seed in any::<[u8; 13]>()) {
            // Oracle: #5888 §3.1; all 100-bit values must round-trip through
            // the canonical five-groups-of-four Crockford representation.
            seed[0] &= 0x0f;
            let code = RecoveryCode::from_seed_bytes(seed).unwrap();
            let printed = code.to_string();
            let parsed = RecoveryCode::parse(&printed).unwrap();
            prop_assert_eq!(parsed.to_string(), printed);
        }
    }

    #[test]
    fn native_setup_signs_and_verifies_the_recovery_genesis_link() {
        // Oracle: #5884 §§4, 7-8; a genesis is valid only when both signed
        // artefacts bind the same stable identity and recovery-set digest.
        let key = SigningKey::from_bytes(&[7; 32]);
        let code = RecoveryCode::from_seed_bytes(from_hex::<13>("000102030405060708090a0b0c"))
            .unwrap();
        let printed_code = code.to_string();
        let recovery_seed = code
            .derive_key_seed(&key.verifying_key().to_bytes(), 0)
            .unwrap();
        let recovery_public = SigningKey::from_bytes(&recovery_seed)
            .verifying_key()
            .to_bytes();
        let mut slots = [[9; 32]; RECOVERY_SLOT_COUNT];
        slots[0] = recovery_key_commitment(&recovery_public);
        let recovery_set = RecoverySet {
            identity: key.verifying_key().to_bytes(),
            set_generation: 1,
            slots,
            created_at: 0,
        }
        .sign(&key)
        .unwrap();
        let statement = SetupStatement {
            identity: key.verifying_key().to_bytes(),
            custody_variant: CustodyVariant::C,
            recovery_set: recovery_set.digest().unwrap(),
            prev: None,
            created_at: 20_000,
        }
        .sign(&key)
        .unwrap();
        assert_eq!(statement.verify_recovery_set(&recovery_set), Ok(()));
        let encoded_recovery = recovery_set.canonical_bytes().unwrap();
        assert!(!encoded_recovery
            .windows(printed_code.len())
            .any(|window| window == printed_code.as_bytes()));
        let decoded_recovery = SignedRecoverySet::from_canonical_bytes(&encoded_recovery).unwrap();
        assert_eq!(decoded_recovery, recovery_set);
        let encoded_statement = statement.canonical_bytes().unwrap();
        let decoded_statement =
            SignedSetupStatement::from_canonical_bytes(&encoded_statement).unwrap();
        assert_eq!(decoded_statement, statement);
        assert_eq!(
            decoded_statement.verify_recovery_set(&decoded_recovery),
            Ok(())
        );

        let mut tampered_set = recovery_set.clone();
        tampered_set.recovery_set.slots[0] = [8; 32];
        assert!(tampered_set.verify().is_err());
        assert_eq!(
            statement.verify_recovery_set(&tampered_set),
            Err(SetupError::RecoverySet(RecoverySetError::InvalidSignature))
        );
    }

    #[test]
    fn native_setup_rejects_non_genesis_and_wrong_key() {
        // Oracle: #5884 §§4 and 8; exactly one setup genesis is allowed.
        let key = SigningKey::from_bytes(&[7; 32]);
        let wrong_key = SigningKey::from_bytes(&[8; 32]);
        let statement = SetupStatement {
            identity: key.verifying_key().to_bytes(),
            custody_variant: CustodyVariant::B,
            recovery_set: [5; 32],
            prev: None,
            created_at: 20_000,
        };
        assert_eq!(statement.sign(&wrong_key), Err(SetupError::InvalidGenesis));
        let mut successor = statement;
        successor.prev = Some([6; 32]);
        assert_eq!(successor.sign(&key), Err(SetupError::InvalidGenesis));
    }
}
