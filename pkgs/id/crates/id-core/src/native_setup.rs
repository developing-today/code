//! Shared native setup and generation-1 recovery primitives (#20411).
//!
//! Recovery code derivation follows the settled #5888 vector. The public
//! recovery set contains only SHA-256 commitments to derived Ed25519 public
//! keys; plaintext recovery codes and private seeds stay with the caller.

/// Number of recovery slots in every current recovery set (#5888).
pub const RECOVERY_SLOT_COUNT: usize = 10;

/// Derive one recovery Ed25519 seed from the code's 100-bit seed.
///
/// Oracle: #5888 §3.2's published deterministic vector. The seed is exactly
/// 13 bytes with the upper four bits clear; `slot` is the zero-based slot.
pub fn derive_recovery_key_seed(
    _identity: &[u8; 32],
    _seed_bytes: &[u8; 13],
    _slot: u8,
) -> Result<[u8; 32], RecoveryCodeError> {
    // Failing-first scaffold: the behavioral test below must fail on this
    // commit without failing to compile or relying on a missing symbol.
    Ok([0; 32])
}

/// Errors while decoding or deriving a recovery code.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecoveryCodeError {
    /// The seed did not encode exactly 100 bits.
    #[error("recovery seed must have exactly 100 bits")]
    InvalidSeed,
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let identity = from_hex::<32>(
            "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f",
        );
        let seed = from_hex::<13>("000102030405060708090a0b0c");
        let actual = derive_recovery_key_seed(&identity, &seed, 0).unwrap();
        assert_eq!(
            actual,
            from_hex::<32>("ff8bb0c3394081cb029d87da441dd3f444ea6e508e6d6c8d1d175a11e210f99a")
        );
    }
}
