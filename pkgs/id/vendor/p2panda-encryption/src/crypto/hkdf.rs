// SPDX-License-Identifier: MIT OR Apache-2.0

//! Hashed Message Authentication Code (HMAC)-based key derivation function (HKDF) using
//! "hash-mode" with SHA256.
//!
//! <https://www.rfc-editor.org/rfc/rfc5869>
use hkdf::Hkdf;
use sha2::Sha256;
use thiserror::Error;

pub fn hkdf<const N: usize>(
    salt: &[u8],
    ikm: &[u8],
    info: Option<&[u8]>,
) -> Result<[u8; N], HkdfError> {
    let salt = if salt.is_empty() { None } else { Some(salt) };
    // hkdf-audit: legacy=public wrapper accepts caller-supplied protocol info; changing its API needs migration review
    let hk = Hkdf::<Sha256>::new(salt, ikm);
    let mut okm = [0u8; N];
    // hkdf-audit: legacy=wrapper preserves its existing optional-info API pending protocol migration
    hk.expand(info.unwrap_or_default(), &mut okm)
        .map_err(|_| HkdfError::InvalidArguments)?;
    Ok(okm)
}

#[derive(Debug, Error)]
pub enum HkdfError {
    #[error("arguments too large for hkdf")]
    InvalidArguments,
}

#[cfg(test)]
mod tests {
    use super::hkdf;

    #[test]
    fn key_material_len() {
        // hkdf-audit: legacy=baseline test for the wrapper's existing empty-info behavior
        let result_1: [u8; 18] = hkdf(b"salt", b"ikm", None).unwrap();
        assert_eq!(result_1.len(), 18);
    }

    #[test]
    fn info_needs_to_match() {
        // hkdf-audit: info=info
        let result_1: [u8; 18] = hkdf(b"salt", b"ikm", Some(b"info")).unwrap();
        // hkdf-audit: info=info
        let result_2: [u8; 18] = hkdf(b"salt", b"ikm", Some(b"info")).unwrap();
        // hkdf-audit: info=different info
        let result_3: [u8; 18] = hkdf(b"salt", b"ikm", Some(b"different info")).unwrap();
        assert_eq!(result_1, result_2);
        assert_ne!(result_2, result_3);
    }

    fn assert_rfc5869_vector<const N: usize>(salt: &[u8], ikm: &[u8], info: &[u8], expected: &str) {
        // hkdf-audit: info=the RFC 5869 vector's input info
        let output = hkdf::<N>(salt, ikm, Some(info)).unwrap();
        assert_eq!(hex::encode(output), expected);
    }

    #[test]
    fn rfc5869_sha256_appendix_a_vectors() {
        // RFC 5869 Appendix A.1: short inputs, explicit salt and info.
        let ikm = [0x0b; 22];
        let salt = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c,
        ];
        let info = [0xf0, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9];
        assert_rfc5869_vector::<42>(
            &salt,
            &ikm,
            &info,
            concat!(
                "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf",
                "34007208d5b887185865"
            ),
        );

        // RFC 5869 Appendix A.2: long inputs and output spanning multiple blocks.
        let ikm: [u8; 80] = std::array::from_fn(|i| i as u8);
        let salt: [u8; 80] = std::array::from_fn(|i| 0x60 + i as u8);
        let info: [u8; 80] = std::array::from_fn(|i| 0xb0 + i as u8);
        assert_rfc5869_vector::<82>(
            &salt,
            &ikm,
            &info,
            concat!(
                "b11e398dc80327a1c8e7f78c596a49344f012eda2d4efad8a050cc4c19afa97c",
                "59045a99cac7827271cb41c65e590e09da3275600c2f09b8367793a9aca3db71",
                "cc30c58179ec3e87c14c01d5c1f3434f1d87"
            ),
        );

        // RFC 5869 Appendix A.3: empty salt and info.
        assert_rfc5869_vector::<42>(
            &[],
            &[0x0b; 22],
            &[],
            concat!(
                "8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d",
                "9d201395faa4b61a96c8"
            ),
        );
    }
}
