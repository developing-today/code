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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use ed25519_dalek::{Signer as _, SigningKey};
    use proptest::prelude::*;

    use super::super::hex::encode_hex;
    use super::*;

    proptest! {
        #[test]
        fn prop_module_signing_message_has_domain_prefix_and_blake3_digest(
            wasm in proptest::collection::vec(any::<u8>(), 0..512),
        ) {
            let msg = module_signing_message(&wasm);
            let prefix = b"developing-today/id-world-module/v1\0";
            prop_assert_eq!(msg.len(), prefix.len() + 32);
            prop_assert!(msg.starts_with(prefix));
            let digest = blake3::hash(&wasm);
            prop_assert_eq!(&msg[prefix.len()..], digest.as_bytes());
            prop_assert_eq!(msg, module_signing_message(&wasm));
        }

        #[test]
        fn prop_secret_eq_matches_slice_equality(
            a in proptest::collection::vec(any::<u8>(), 0..128),
            b in proptest::collection::vec(any::<u8>(), 0..128),
        ) {
            prop_assert_eq!(secret_eq(&a, &b), a == b);
            prop_assert!(secret_eq(&a, &a));
        }

        #[test]
        fn prop_verify_module_signature_accepts_valid_and_rejects_tampered_or_untrusted(
            seed in any::<[u8; 32]>(),
            other_seed in any::<[u8; 32]>(),
            wasm in proptest::collection::vec(any::<u8>(), 1..256),
            flip_idx in any::<usize>(),
        ) {
            let signing_key = SigningKey::from_bytes(&seed);
            let pub_bytes = signing_key.verifying_key().to_bytes();
            let sig = signing_key.sign(&module_signing_message(&wasm));
            let module_sig = ModuleSignature {
                public_key: encode_hex(&pub_bytes),
                signature: encode_hex(&sig.to_bytes()),
            };

            // Empty trust list permits unsigned and signed uploads alike.
            prop_assert!(verify_module_signature(&[], &wasm, None).is_ok());
            prop_assert!(verify_module_signature(&[], &wasm, Some(&module_sig)).is_ok());

            // Non-empty trust list accepts matching key + valid signature.
            prop_assert!(verify_module_signature(&[pub_bytes], &wasm, Some(&module_sig)).is_ok());
            // Missing signature is refused when trust list is non-empty.
            prop_assert!(verify_module_signature(&[pub_bytes], &wasm, None).is_err());

            // Tampering any payload byte invalidates the signature.
            let mut tampered = wasm.clone();
            let idx = flip_idx % tampered.len();
            tampered[idx] ^= 0x01;
            prop_assert!(verify_module_signature(&[pub_bytes], &tampered, Some(&module_sig)).is_err());

            // Untrusted key is refused when distinct from signer.
            let other_pub = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
            if other_pub != pub_bytes {
                prop_assert!(
                    verify_module_signature(&[other_pub], &wasm, Some(&module_sig)).is_err()
                );
            }
        }

        #[test]
        fn prop_module_hash_is_deterministic_and_non_empty(
            wasm in proptest::collection::vec(any::<u8>(), 0..256),
        ) {
            let h1 = module_hash(&wasm);
            let h2 = module_hash(&wasm);
            prop_assert!(!h1.is_empty());
            prop_assert_eq!(h1, h2);
        }
    }
}
