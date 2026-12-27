//! Module-content signing for world sessions: the canonical module
//! hash, the domain-separated signing message, publisher trust-list
//! verification, and the constant-time secret comparison. Extracted
//! from `world_session` so that module stays under the production-line
//! guard limit (#1411, #19013); re-exported from `world_session` so
//! every existing path is unchanged.

use iroh_blobs::Hash;
use subtle::ConstantTimeEq as _;

use super::hex::decode_hex;
use super::types::{InstallError, ModuleSignature};

/// Canonical content identifier expected in an install-begin frame.
#[must_use]
pub fn module_hash(wasm: &[u8]) -> String {
    Hash::new(wasm).to_string()
}

/// The exact message a [`ModuleSignature`] signs for `wasm`.
///
/// It is `b"developing-today/id-world-module/v1\0"` followed by the 32-byte
/// BLAKE3 digest of the module bytes. Program bundles (#8280) sign their
/// payload with this same message so a bundle installs into a trust-listed
/// world.
#[must_use]
pub fn module_signing_message(wasm: &[u8]) -> Vec<u8> {
    let mut message = b"developing-today/id-world-module/v1\0".to_vec();
    message.extend_from_slice(blake3::hash(wasm).as_bytes());
    message
}

/// Verify an upload against the configured publisher trust list. Signatures
/// cover a domain-separated BLAKE3 digest, not a transport-specific encoding.
pub(crate) fn verify_module_signature(
    trusted_keys: &[[u8; 32]],
    wasm: &[u8],
    signature: Option<&ModuleSignature>,
) -> Result<(), InstallError> {
    if trusted_keys.is_empty() {
        return Ok(());
    }
    let signature = signature.ok_or(InstallError::UntrustedModule)?;
    let public_key = decode_hex(&signature.public_key).ok_or(InstallError::UntrustedModule)?;
    let public_key: [u8; 32] = public_key
        .try_into()
        .map_err(|_| InstallError::UntrustedModule)?;
    if !trusted_keys.contains(&public_key) {
        return Err(InstallError::UntrustedModule);
    }
    let signature_bytes = decode_hex(&signature.signature).ok_or(InstallError::UntrustedModule)?;
    let signature_bytes: [u8; 64] = signature_bytes
        .try_into()
        .map_err(|_| InstallError::UntrustedModule)?;
    let key = ed25519_dalek::VerifyingKey::from_bytes(&public_key)
        .map_err(|_| InstallError::UntrustedModule)?;
    let signature = ed25519_dalek::Signature::from_bytes(&signature_bytes);
    key.verify_strict(&module_signing_message(wasm), &signature)
        .map_err(|_| InstallError::UntrustedModule)
}

/// Constant-time (for equal lengths) secret comparison.
#[must_use]
pub fn secret_eq(expected: &[u8], supplied: &[u8]) -> bool {
    expected.len() == supplied.len() && bool::from(expected.ct_eq(supplied))
}
