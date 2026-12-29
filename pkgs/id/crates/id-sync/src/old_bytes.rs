//! Old-bytes import contract (IDEA-0175, refs #22976).
//!
//! An imported signed record is judged by the profile its bytes are in,
//! before any field is interpreted, and the bytes themselves stay the
//! record:
//!
//! 1. **Profile first.** [`verify_record`] names the profile with
//!    [`record_profile`] and hands the bytes to that profile's verifier
//!    only: a legacy JSON [`SignedArtifact`] is checked by
//!    [`SignedArtifact::verify`], a deterministic-CBOR envelope by
//!    [`Envelope::verify`], after checking that its bytes are exactly its
//!    canonical encoding.
//! 2. **Profile plus digest out.** A [`VerifiedRecord`] returns the
//!    profile and the BLAKE3 digest of the exact bytes verified, so a
//!    caller can store, index and dedupe by what was signed.
//! 3. **Original bytes kept.** The verified record owns those bytes and
//!    offers no way to change them.
//! 4. **Upgrades are derived views.** [`VerifiedRecord::derive`] builds a
//!    [`DerivedView`] that names its source digest and profile and the
//!    derivation that produced it. A view is never the record: it can be
//!    dropped and derived again from the original at any time.

use std::fmt;

use id_core::hash_profile::ProfileDispatch;
use id_core::signed_envelope::Envelope;

use crate::artifact::{ProfileError, RecordProfile, SignedArtifact, record_profile};

/// Largest record this contract imports, in bytes.
pub const MAX_RECORD_BYTES: usize = 4 * 1024 * 1024;

/// Why imported bytes were refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OldBytesError {
    /// The bytes exceed [`MAX_RECORD_BYTES`].
    TooLarge,
    /// The bytes open no known profile.
    Profile(ProfileError),
    /// The bytes do not parse under their profile.
    Malformed(String),
    /// A CBOR envelope's bytes are not its canonical encoding.
    NotCanonical,
    /// The record parsed but did not verify.
    Unverified(String),
}

impl fmt::Display for OldBytesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => write!(f, "record exceeds {MAX_RECORD_BYTES} bytes"),
            Self::Profile(error) => write!(f, "{error}"),
            Self::Malformed(why) => write!(f, "record does not parse: {why}"),
            Self::NotCanonical => f.write_str("envelope bytes are not canonical"),
            Self::Unverified(why) => write!(f, "record does not verify: {why}"),
        }
    }
}

impl std::error::Error for OldBytesError {}

/// A signed record that verified under its own profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedRecord {
    profile: RecordProfile,
    digest: [u8; 32],
    original: Vec<u8>,
}

impl VerifiedRecord {
    /// The profile the record was verified under.
    #[must_use]
    pub const fn profile(&self) -> RecordProfile {
        self.profile
    }

    /// BLAKE3 of the exact bytes verified.
    #[must_use]
    pub const fn digest(&self) -> &[u8; 32] {
        &self.digest
    }

    /// The original bytes, unchanged.
    #[must_use]
    pub fn original(&self) -> &[u8] {
        &self.original
    }

    /// Derives a view from the original bytes under `derivation`, such as
    /// `"artifact-json-to-envelope/v1"`. The view records its source.
    ///
    /// # Errors
    ///
    /// Whatever `derive` returns.
    pub fn derive<T, E>(
        &self,
        derivation: &'static str,
        derive: impl FnOnce(RecordProfile, &[u8]) -> Result<T, E>,
    ) -> Result<DerivedView<T>, E> {
        Ok(DerivedView {
            source_digest: self.digest,
            source_profile: self.profile,
            derivation,
            view: derive(self.profile, &self.original)?,
        })
    }
}

/// An upgraded representation of a verified record, never the record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedView<T> {
    /// The digest of the original bytes it was derived from.
    pub source_digest: [u8; 32],
    /// The profile of those bytes.
    pub source_profile: RecordProfile,
    /// Which derivation produced it.
    pub derivation: &'static str,
    /// The view itself.
    pub view: T,
}

impl<T> DerivedView<T> {
    /// Whether this view was derived from `record`.
    #[must_use]
    pub fn derived_from(&self, record: &VerifiedRecord) -> bool {
        self.source_digest == record.digest && self.source_profile == record.profile
    }
}

/// Verifies imported `bytes` under the profile they are in, keeping them.
///
/// # Errors
///
/// [`OldBytesError`] naming the first check that failed.
pub fn verify_record(
    bytes: &[u8],
    dispatch: &ProfileDispatch,
) -> Result<VerifiedRecord, OldBytesError> {
    if bytes.len() > MAX_RECORD_BYTES {
        return Err(OldBytesError::TooLarge);
    }
    let profile = record_profile(bytes).map_err(OldBytesError::Profile)?;
    match profile {
        RecordProfile::LegacyArtifactJson => {
            let artifact: SignedArtifact = serde_json::from_slice(bytes)
                .map_err(|error| OldBytesError::Malformed(error.to_string()))?;
            artifact
                .verify()
                .map_err(|error| OldBytesError::Unverified(format!("{error:#}")))?;
        }
        RecordProfile::SignedEnvelopeCbor => {
            let envelope = Envelope::decode(bytes)
                .map_err(|error| OldBytesError::Malformed(error.to_string()))?;
            let canonical = envelope
                .canonical_bytes()
                .map_err(|error| OldBytesError::Malformed(error.to_string()))?;
            if canonical != bytes {
                return Err(OldBytesError::NotCanonical);
            }
            envelope
                .verify(dispatch)
                .map_err(|error| OldBytesError::Unverified(error.to_string()))?;
        }
    }
    Ok(VerifiedRecord {
        profile,
        digest: *blake3::hash(bytes).as_bytes(),
        original: bytes.to_vec(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use ed25519_dalek::SigningKey;

    use super::*;

    fn artifact_bytes() -> Vec<u8> {
        let key = SigningKey::from_bytes(&[3; 32]);
        let artifact = SignedArtifact::sign(
            &key,
            1,
            "",
            "example.note",
            serde_json::json!({"title": "old bytes"}),
        )
        .unwrap();
        serde_json::to_vec(&artifact).unwrap()
    }

    #[test]
    fn legacy_artifact_verifies_with_profile_digest_and_original() {
        let bytes = artifact_bytes();
        let record = verify_record(&bytes, &ProfileDispatch::default()).unwrap();
        assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        assert_eq!(record.digest(), blake3::hash(&bytes).as_bytes());
        assert_eq!(record.original(), bytes.as_slice());
    }

    #[test]
    fn derived_views_name_their_source() {
        let bytes = artifact_bytes();
        let record = verify_record(&bytes, &ProfileDispatch::default()).unwrap();
        let view = record
            .derive("artifact-json-to-value/v1", |_, original| {
                serde_json::from_slice::<serde_json::Value>(original)
            })
            .unwrap();
        assert!(view.derived_from(&record));
        assert_eq!(view.derivation, "artifact-json-to-value/v1");
        assert_eq!(
            record.original(),
            bytes.as_slice(),
            "the original is untouched"
        );
    }

    #[test]
    fn tampered_or_unknown_bytes_are_refused() {
        let mut bytes = artifact_bytes();
        let text = String::from_utf8(bytes.clone()).unwrap();
        let tampered = text.replace("old bytes", "new bytes");
        assert!(matches!(
            verify_record(tampered.as_bytes(), &ProfileDispatch::default()),
            Err(OldBytesError::Unverified(_))
        ));
        assert!(matches!(
            verify_record(b" {}", &ProfileDispatch::default()),
            Err(OldBytesError::Profile(_))
        ));
        assert!(matches!(
            verify_record(&[], &ProfileDispatch::default()),
            Err(OldBytesError::Profile(_))
        ));
        bytes.truncate(bytes.len() / 2);
        assert!(matches!(
            verify_record(&bytes, &ProfileDispatch::default()),
            Err(OldBytesError::Malformed(_))
        ));
        // A CBOR map head that is not an envelope.
        assert!(matches!(
            verify_record(&[0xa0], &ProfileDispatch::default()),
            Err(OldBytesError::Malformed(_))
        ));
    }
}
