//! Signed, collision-preserving string-path name candidates (A-9121.1).
//!
//! Names retain their original UTF-8 spelling. A namespace may opt into
//! an NFKC/case-fold comparison profile for lookup, but comparison never
//! rewrites the stored name. Every target assertion remains a separately
//! signed candidate, so a collision is data rather than an implicit
//! winner.

use std::collections::BTreeSet;
use std::fmt;

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use id_core::canonical_cbor::{CborError, Value, encode_canonical};
use id_core::id_shape::{ContentId, HashProfile, IdShapeError};
use unicode_normalization::UnicodeNormalization;

/// Versioned signing domain for name candidate assertions.
pub const NAME_CANDIDATE_DOMAIN: &str = "id.name-candidate/v1";
/// Record version written by this module.
pub const RECORD_VERSION: u64 = 1;
/// Maximum byte length of source and scope labels.
pub const MAX_LABEL_BYTES: usize = 256;

/// The namespace comparison profile. Neither profile changes the stored
/// components returned by [`NamePath::components`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ComparisonProfile {
    /// Compare components byte-for-byte as UTF-8 strings.
    Exact,
    /// Compare NFKC-normalized components under full Unicode case
    /// folding (CaseFolding.txt `C` + `F` mappings, so `ß` folds to
    /// `ss` and final sigma to sigma).
    NfkcCaseFold,
}

impl ComparisonProfile {
    fn token(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::NfkcCaseFold => "nfkc-casefold",
        }
    }
}

/// A path of human name components plus its namespace comparison profile.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NamePath {
    components: Vec<String>,
    profile: ComparisonProfile,
}

impl NamePath {
    /// Construct a non-empty path without changing its original spelling.
    pub fn new(
        components: impl IntoIterator<Item = impl Into<String>>,
        profile: ComparisonProfile,
    ) -> Result<Self, NameCandidateError> {
        let components = components.into_iter().map(Into::into).collect::<Vec<_>>();
        if components.is_empty() {
            return Err(NameCandidateError::Invalid("name path must not be empty"));
        }
        if components
            .iter()
            .any(|component| component.is_empty() || component.chars().any(char::is_control))
        {
            return Err(NameCandidateError::Invalid(
                "name components must be non-empty and contain no controls",
            ));
        }
        Ok(Self {
            components,
            profile,
        })
    }

    /// The exact source spelling, in path order.
    #[must_use]
    pub fn components(&self) -> &[String] {
        &self.components
    }

    /// The configured comparison profile.
    #[must_use]
    pub const fn profile(&self) -> ComparisonProfile {
        self.profile
    }

    /// The lookup key. Original components remain untouched.
    #[must_use]
    pub fn comparison_key(&self) -> Vec<String> {
        self.components
            .iter()
            .map(|component| match self.profile {
                ComparisonProfile::Exact => component.clone(),
                ComparisonProfile::NfkcCaseFold => nfkc_case_fold(component),
            })
            .collect()
    }
}

/// Why a candidate or lookup was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameCandidateError {
    /// A field violates the candidate contract.
    Invalid(&'static str),
    /// Canonical record encoding failed.
    Cbor(CborError),
    /// An embedded content identity failed to compute.
    Id(IdShapeError),
    /// The signer key bytes are not a valid Ed25519 public key.
    BadKey,
    /// The signed assertion does not verify.
    BadSignature,
}

impl fmt::Display for NameCandidateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(problem) => f.write_str(problem),
            Self::Cbor(error) => write!(f, "candidate encoding: {error}"),
            Self::Id(error) => write!(f, "candidate identity: {error}"),
            Self::BadKey => f.write_str("candidate signer key is invalid"),
            Self::BadSignature => f.write_str("candidate signature is invalid"),
        }
    }
}

impl std::error::Error for NameCandidateError {}

impl From<CborError> for NameCandidateError {
    fn from(error: CborError) -> Self {
        Self::Cbor(error)
    }
}

impl From<IdShapeError> for NameCandidateError {
    fn from(error: IdShapeError) -> Self {
        Self::Id(error)
    }
}

/// One signed name-to-target assertion. Candidates are not deduplicated:
/// distinct signed claims remain distinct even when their comparison keys
/// collide or their targets are equal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameCandidate {
    name: NamePath,
    target: Vec<u8>,
    source: String,
    scope: String,
    freshness: u64,
    signer: [u8; 32],
    signature: [u8; 64],
}

impl NameCandidate {
    /// Sign a candidate assertion with the supplied signer and scope.
    pub fn sign(
        name: NamePath,
        target: Vec<u8>,
        source: impl Into<String>,
        scope: impl Into<String>,
        freshness: u64,
        key: &SigningKey,
    ) -> Result<Self, NameCandidateError> {
        let source = source.into();
        let scope = scope.into();
        checked_label(&source)?;
        checked_label(&scope)?;
        let signer = key.verifying_key().to_bytes();
        let unsigned = unsigned_value(&name, &target, &source, &scope, freshness, &signer);
        let signature = key
            .sign(&signature_preimage(&encode_canonical(&unsigned)?))
            .to_bytes();
        Ok(Self {
            name,
            target,
            source,
            scope,
            freshness,
            signer,
            signature,
        })
    }

    /// Verify the signature and all signed fields.
    pub fn verify(&self) -> Result<(), NameCandidateError> {
        checked_label(&self.source)?;
        checked_label(&self.scope)?;
        let key = VerifyingKey::from_bytes(&self.signer).map_err(|_| NameCandidateError::BadKey)?;
        let unsigned = unsigned_value(
            &self.name,
            &self.target,
            &self.source,
            &self.scope,
            self.freshness,
            &self.signer,
        );
        key.verify_strict(
            &signature_preimage(&encode_canonical(&unsigned)?),
            &Signature::from_bytes(&self.signature),
        )
        .map_err(|_| NameCandidateError::BadSignature)
    }

    /// The original name path.
    #[must_use]
    pub const fn name(&self) -> &NamePath {
        &self.name
    }

    /// The signed target assertion bytes.
    #[must_use]
    pub fn target(&self) -> &[u8] {
        &self.target
    }

    /// The source/provenance label.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The authorization scope carried by the assertion.
    #[must_use]
    pub fn scope(&self) -> &str {
        &self.scope
    }

    /// The signer public key bytes.
    #[must_use]
    pub const fn signer(&self) -> &[u8; 32] {
        &self.signer
    }

    /// A stable identity for this complete signed candidate.
    pub fn candidate_id(&self) -> Result<ContentId, NameCandidateError> {
        ContentId::of_bytes(HashProfile::RawBlake3_256, &self.canonical_bytes()?)
            .map_err(Into::into)
    }

    /// Canonical bytes for storage or transport.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, NameCandidateError> {
        let mut entries = unsigned_entries(
            &self.name,
            &self.target,
            &self.source,
            &self.scope,
            self.freshness,
            &self.signer,
        );
        entries.push((text("signature"), Value::Bytes(self.signature.to_vec())));
        Ok(encode_canonical(&Value::Map(entries))?)
    }
}

/// A small in-memory candidate collection representing the storage/query
/// seam. Persistence adapters can store each candidate's canonical bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameCandidateStore {
    candidates: Vec<NameCandidate>,
}

impl NameCandidateStore {
    /// Verify and retain one candidate. Existing candidates are never
    /// replaced, so collisions remain observable.
    pub fn insert(&mut self, candidate: NameCandidate) -> Result<(), NameCandidateError> {
        candidate.verify()?;
        self.candidates.push(candidate);
        Ok(())
    }

    /// Return all authorized candidates matching the configured comparison
    /// key, deterministically ordered by their signed candidate identity.
    pub fn query(
        &self,
        name: &NamePath,
        authorized_signers: &BTreeSet<[u8; 32]>,
    ) -> Result<Vec<NameCandidate>, NameCandidateError> {
        let key = name.comparison_key();
        let mut matches = Vec::new();
        for candidate in &self.candidates {
            if !authorized_signers.contains(candidate.signer()) {
                continue;
            }
            candidate.verify()?;
            if candidate.name().profile() == name.profile()
                && candidate.name().comparison_key() == key
            {
                matches.push((
                    candidate.candidate_id()?.digest().to_vec(),
                    candidate.clone(),
                ));
            }
        }
        matches.sort_by(|left, right| left.0.cmp(&right.0));
        Ok(matches
            .into_iter()
            .map(|(_, candidate)| candidate)
            .collect())
    }
}

/// Full Unicode case folding (CaseFolding.txt `C` + `F` mappings) for one
/// character, as a string slice. Characters whose full fold differs from
/// their simple lowercase mapping are listed explicitly (generated from
/// Unicode 15.0 CaseFolding data: `ß` -> `ss`, final sigma -> sigma,
/// Cherokee folds to the uppercase form, and so on); every other character
/// folds by its lowercase mapping, which the caller applies.
fn full_case_fold(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{b5}' => "\u{3bc}",
        '\u{df}' => "\u{73}\u{73}",
        '\u{149}' => "\u{2bc}\u{6e}",
        '\u{17f}' => "\u{73}",
        '\u{1f0}' => "\u{6a}\u{30c}",
        '\u{345}' => "\u{3b9}",
        '\u{390}' => "\u{3b9}\u{308}\u{301}",
        '\u{3b0}' => "\u{3c5}\u{308}\u{301}",
        '\u{3c2}' => "\u{3c3}",
        '\u{3d0}' => "\u{3b2}",
        '\u{3d1}' => "\u{3b8}",
        '\u{3d5}' => "\u{3c6}",
        '\u{3d6}' => "\u{3c0}",
        '\u{3f0}' => "\u{3ba}",
        '\u{3f1}' => "\u{3c1}",
        '\u{3f5}' => "\u{3b5}",
        '\u{587}' => "\u{565}\u{582}",
        '\u{13a0}' => "\u{13a0}",
        '\u{13a1}' => "\u{13a1}",
        '\u{13a2}' => "\u{13a2}",
        '\u{13a3}' => "\u{13a3}",
        '\u{13a4}' => "\u{13a4}",
        '\u{13a5}' => "\u{13a5}",
        '\u{13a6}' => "\u{13a6}",
        '\u{13a7}' => "\u{13a7}",
        '\u{13a8}' => "\u{13a8}",
        '\u{13a9}' => "\u{13a9}",
        '\u{13aa}' => "\u{13aa}",
        '\u{13ab}' => "\u{13ab}",
        '\u{13ac}' => "\u{13ac}",
        '\u{13ad}' => "\u{13ad}",
        '\u{13ae}' => "\u{13ae}",
        '\u{13af}' => "\u{13af}",
        '\u{13b0}' => "\u{13b0}",
        '\u{13b1}' => "\u{13b1}",
        '\u{13b2}' => "\u{13b2}",
        '\u{13b3}' => "\u{13b3}",
        '\u{13b4}' => "\u{13b4}",
        '\u{13b5}' => "\u{13b5}",
        '\u{13b6}' => "\u{13b6}",
        '\u{13b7}' => "\u{13b7}",
        '\u{13b8}' => "\u{13b8}",
        '\u{13b9}' => "\u{13b9}",
        '\u{13ba}' => "\u{13ba}",
        '\u{13bb}' => "\u{13bb}",
        '\u{13bc}' => "\u{13bc}",
        '\u{13bd}' => "\u{13bd}",
        '\u{13be}' => "\u{13be}",
        '\u{13bf}' => "\u{13bf}",
        '\u{13c0}' => "\u{13c0}",
        '\u{13c1}' => "\u{13c1}",
        '\u{13c2}' => "\u{13c2}",
        '\u{13c3}' => "\u{13c3}",
        '\u{13c4}' => "\u{13c4}",
        '\u{13c5}' => "\u{13c5}",
        '\u{13c6}' => "\u{13c6}",
        '\u{13c7}' => "\u{13c7}",
        '\u{13c8}' => "\u{13c8}",
        '\u{13c9}' => "\u{13c9}",
        '\u{13ca}' => "\u{13ca}",
        '\u{13cb}' => "\u{13cb}",
        '\u{13cc}' => "\u{13cc}",
        '\u{13cd}' => "\u{13cd}",
        '\u{13ce}' => "\u{13ce}",
        '\u{13cf}' => "\u{13cf}",
        '\u{13d0}' => "\u{13d0}",
        '\u{13d1}' => "\u{13d1}",
        '\u{13d2}' => "\u{13d2}",
        '\u{13d3}' => "\u{13d3}",
        '\u{13d4}' => "\u{13d4}",
        '\u{13d5}' => "\u{13d5}",
        '\u{13d6}' => "\u{13d6}",
        '\u{13d7}' => "\u{13d7}",
        '\u{13d8}' => "\u{13d8}",
        '\u{13d9}' => "\u{13d9}",
        '\u{13da}' => "\u{13da}",
        '\u{13db}' => "\u{13db}",
        '\u{13dc}' => "\u{13dc}",
        '\u{13dd}' => "\u{13dd}",
        '\u{13de}' => "\u{13de}",
        '\u{13df}' => "\u{13df}",
        '\u{13e0}' => "\u{13e0}",
        '\u{13e1}' => "\u{13e1}",
        '\u{13e2}' => "\u{13e2}",
        '\u{13e3}' => "\u{13e3}",
        '\u{13e4}' => "\u{13e4}",
        '\u{13e5}' => "\u{13e5}",
        '\u{13e6}' => "\u{13e6}",
        '\u{13e7}' => "\u{13e7}",
        '\u{13e8}' => "\u{13e8}",
        '\u{13e9}' => "\u{13e9}",
        '\u{13ea}' => "\u{13ea}",
        '\u{13eb}' => "\u{13eb}",
        '\u{13ec}' => "\u{13ec}",
        '\u{13ed}' => "\u{13ed}",
        '\u{13ee}' => "\u{13ee}",
        '\u{13ef}' => "\u{13ef}",
        '\u{13f0}' => "\u{13f0}",
        '\u{13f1}' => "\u{13f1}",
        '\u{13f2}' => "\u{13f2}",
        '\u{13f3}' => "\u{13f3}",
        '\u{13f4}' => "\u{13f4}",
        '\u{13f5}' => "\u{13f5}",
        '\u{13f8}' => "\u{13f0}",
        '\u{13f9}' => "\u{13f1}",
        '\u{13fa}' => "\u{13f2}",
        '\u{13fb}' => "\u{13f3}",
        '\u{13fc}' => "\u{13f4}",
        '\u{13fd}' => "\u{13f5}",
        '\u{1c80}' => "\u{432}",
        '\u{1c81}' => "\u{434}",
        '\u{1c82}' => "\u{43e}",
        '\u{1c83}' => "\u{441}",
        '\u{1c84}' => "\u{442}",
        '\u{1c85}' => "\u{442}",
        '\u{1c86}' => "\u{44a}",
        '\u{1c87}' => "\u{463}",
        '\u{1c88}' => "\u{a64b}",
        '\u{1e96}' => "\u{68}\u{331}",
        '\u{1e97}' => "\u{74}\u{308}",
        '\u{1e98}' => "\u{77}\u{30a}",
        '\u{1e99}' => "\u{79}\u{30a}",
        '\u{1e9a}' => "\u{61}\u{2be}",
        '\u{1e9b}' => "\u{1e61}",
        '\u{1e9e}' => "\u{73}\u{73}",
        '\u{1f50}' => "\u{3c5}\u{313}",
        '\u{1f52}' => "\u{3c5}\u{313}\u{300}",
        '\u{1f54}' => "\u{3c5}\u{313}\u{301}",
        '\u{1f56}' => "\u{3c5}\u{313}\u{342}",
        '\u{1f80}' => "\u{1f00}\u{3b9}",
        '\u{1f81}' => "\u{1f01}\u{3b9}",
        '\u{1f82}' => "\u{1f02}\u{3b9}",
        '\u{1f83}' => "\u{1f03}\u{3b9}",
        '\u{1f84}' => "\u{1f04}\u{3b9}",
        '\u{1f85}' => "\u{1f05}\u{3b9}",
        '\u{1f86}' => "\u{1f06}\u{3b9}",
        '\u{1f87}' => "\u{1f07}\u{3b9}",
        '\u{1f88}' => "\u{1f00}\u{3b9}",
        '\u{1f89}' => "\u{1f01}\u{3b9}",
        '\u{1f8a}' => "\u{1f02}\u{3b9}",
        '\u{1f8b}' => "\u{1f03}\u{3b9}",
        '\u{1f8c}' => "\u{1f04}\u{3b9}",
        '\u{1f8d}' => "\u{1f05}\u{3b9}",
        '\u{1f8e}' => "\u{1f06}\u{3b9}",
        '\u{1f8f}' => "\u{1f07}\u{3b9}",
        '\u{1f90}' => "\u{1f20}\u{3b9}",
        '\u{1f91}' => "\u{1f21}\u{3b9}",
        '\u{1f92}' => "\u{1f22}\u{3b9}",
        '\u{1f93}' => "\u{1f23}\u{3b9}",
        '\u{1f94}' => "\u{1f24}\u{3b9}",
        '\u{1f95}' => "\u{1f25}\u{3b9}",
        '\u{1f96}' => "\u{1f26}\u{3b9}",
        '\u{1f97}' => "\u{1f27}\u{3b9}",
        '\u{1f98}' => "\u{1f20}\u{3b9}",
        '\u{1f99}' => "\u{1f21}\u{3b9}",
        '\u{1f9a}' => "\u{1f22}\u{3b9}",
        '\u{1f9b}' => "\u{1f23}\u{3b9}",
        '\u{1f9c}' => "\u{1f24}\u{3b9}",
        '\u{1f9d}' => "\u{1f25}\u{3b9}",
        '\u{1f9e}' => "\u{1f26}\u{3b9}",
        '\u{1f9f}' => "\u{1f27}\u{3b9}",
        '\u{1fa0}' => "\u{1f60}\u{3b9}",
        '\u{1fa1}' => "\u{1f61}\u{3b9}",
        '\u{1fa2}' => "\u{1f62}\u{3b9}",
        '\u{1fa3}' => "\u{1f63}\u{3b9}",
        '\u{1fa4}' => "\u{1f64}\u{3b9}",
        '\u{1fa5}' => "\u{1f65}\u{3b9}",
        '\u{1fa6}' => "\u{1f66}\u{3b9}",
        '\u{1fa7}' => "\u{1f67}\u{3b9}",
        '\u{1fa8}' => "\u{1f60}\u{3b9}",
        '\u{1fa9}' => "\u{1f61}\u{3b9}",
        '\u{1faa}' => "\u{1f62}\u{3b9}",
        '\u{1fab}' => "\u{1f63}\u{3b9}",
        '\u{1fac}' => "\u{1f64}\u{3b9}",
        '\u{1fad}' => "\u{1f65}\u{3b9}",
        '\u{1fae}' => "\u{1f66}\u{3b9}",
        '\u{1faf}' => "\u{1f67}\u{3b9}",
        '\u{1fb2}' => "\u{1f70}\u{3b9}",
        '\u{1fb3}' => "\u{3b1}\u{3b9}",
        '\u{1fb4}' => "\u{3ac}\u{3b9}",
        '\u{1fb6}' => "\u{3b1}\u{342}",
        '\u{1fb7}' => "\u{3b1}\u{342}\u{3b9}",
        '\u{1fbc}' => "\u{3b1}\u{3b9}",
        '\u{1fbe}' => "\u{3b9}",
        '\u{1fc2}' => "\u{1f74}\u{3b9}",
        '\u{1fc3}' => "\u{3b7}\u{3b9}",
        '\u{1fc4}' => "\u{3ae}\u{3b9}",
        '\u{1fc6}' => "\u{3b7}\u{342}",
        '\u{1fc7}' => "\u{3b7}\u{342}\u{3b9}",
        '\u{1fcc}' => "\u{3b7}\u{3b9}",
        '\u{1fd2}' => "\u{3b9}\u{308}\u{300}",
        '\u{1fd3}' => "\u{3b9}\u{308}\u{301}",
        '\u{1fd6}' => "\u{3b9}\u{342}",
        '\u{1fd7}' => "\u{3b9}\u{308}\u{342}",
        '\u{1fe2}' => "\u{3c5}\u{308}\u{300}",
        '\u{1fe3}' => "\u{3c5}\u{308}\u{301}",
        '\u{1fe4}' => "\u{3c1}\u{313}",
        '\u{1fe6}' => "\u{3c5}\u{342}",
        '\u{1fe7}' => "\u{3c5}\u{308}\u{342}",
        '\u{1ff2}' => "\u{1f7c}\u{3b9}",
        '\u{1ff3}' => "\u{3c9}\u{3b9}",
        '\u{1ff4}' => "\u{3ce}\u{3b9}",
        '\u{1ff6}' => "\u{3c9}\u{342}",
        '\u{1ff7}' => "\u{3c9}\u{342}\u{3b9}",
        '\u{1ffc}' => "\u{3c9}\u{3b9}",
        '\u{ab70}' => "\u{13a0}",
        '\u{ab71}' => "\u{13a1}",
        '\u{ab72}' => "\u{13a2}",
        '\u{ab73}' => "\u{13a3}",
        '\u{ab74}' => "\u{13a4}",
        '\u{ab75}' => "\u{13a5}",
        '\u{ab76}' => "\u{13a6}",
        '\u{ab77}' => "\u{13a7}",
        '\u{ab78}' => "\u{13a8}",
        '\u{ab79}' => "\u{13a9}",
        '\u{ab7a}' => "\u{13aa}",
        '\u{ab7b}' => "\u{13ab}",
        '\u{ab7c}' => "\u{13ac}",
        '\u{ab7d}' => "\u{13ad}",
        '\u{ab7e}' => "\u{13ae}",
        '\u{ab7f}' => "\u{13af}",
        '\u{ab80}' => "\u{13b0}",
        '\u{ab81}' => "\u{13b1}",
        '\u{ab82}' => "\u{13b2}",
        '\u{ab83}' => "\u{13b3}",
        '\u{ab84}' => "\u{13b4}",
        '\u{ab85}' => "\u{13b5}",
        '\u{ab86}' => "\u{13b6}",
        '\u{ab87}' => "\u{13b7}",
        '\u{ab88}' => "\u{13b8}",
        '\u{ab89}' => "\u{13b9}",
        '\u{ab8a}' => "\u{13ba}",
        '\u{ab8b}' => "\u{13bb}",
        '\u{ab8c}' => "\u{13bc}",
        '\u{ab8d}' => "\u{13bd}",
        '\u{ab8e}' => "\u{13be}",
        '\u{ab8f}' => "\u{13bf}",
        '\u{ab90}' => "\u{13c0}",
        '\u{ab91}' => "\u{13c1}",
        '\u{ab92}' => "\u{13c2}",
        '\u{ab93}' => "\u{13c3}",
        '\u{ab94}' => "\u{13c4}",
        '\u{ab95}' => "\u{13c5}",
        '\u{ab96}' => "\u{13c6}",
        '\u{ab97}' => "\u{13c7}",
        '\u{ab98}' => "\u{13c8}",
        '\u{ab99}' => "\u{13c9}",
        '\u{ab9a}' => "\u{13ca}",
        '\u{ab9b}' => "\u{13cb}",
        '\u{ab9c}' => "\u{13cc}",
        '\u{ab9d}' => "\u{13cd}",
        '\u{ab9e}' => "\u{13ce}",
        '\u{ab9f}' => "\u{13cf}",
        '\u{aba0}' => "\u{13d0}",
        '\u{aba1}' => "\u{13d1}",
        '\u{aba2}' => "\u{13d2}",
        '\u{aba3}' => "\u{13d3}",
        '\u{aba4}' => "\u{13d4}",
        '\u{aba5}' => "\u{13d5}",
        '\u{aba6}' => "\u{13d6}",
        '\u{aba7}' => "\u{13d7}",
        '\u{aba8}' => "\u{13d8}",
        '\u{aba9}' => "\u{13d9}",
        '\u{abaa}' => "\u{13da}",
        '\u{abab}' => "\u{13db}",
        '\u{abac}' => "\u{13dc}",
        '\u{abad}' => "\u{13dd}",
        '\u{abae}' => "\u{13de}",
        '\u{abaf}' => "\u{13df}",
        '\u{abb0}' => "\u{13e0}",
        '\u{abb1}' => "\u{13e1}",
        '\u{abb2}' => "\u{13e2}",
        '\u{abb3}' => "\u{13e3}",
        '\u{abb4}' => "\u{13e4}",
        '\u{abb5}' => "\u{13e5}",
        '\u{abb6}' => "\u{13e6}",
        '\u{abb7}' => "\u{13e7}",
        '\u{abb8}' => "\u{13e8}",
        '\u{abb9}' => "\u{13e9}",
        '\u{abba}' => "\u{13ea}",
        '\u{abbb}' => "\u{13eb}",
        '\u{abbc}' => "\u{13ec}",
        '\u{abbd}' => "\u{13ed}",
        '\u{abbe}' => "\u{13ee}",
        '\u{abbf}' => "\u{13ef}",
        '\u{fb00}' => "\u{66}\u{66}",
        '\u{fb01}' => "\u{66}\u{69}",
        '\u{fb02}' => "\u{66}\u{6c}",
        '\u{fb03}' => "\u{66}\u{66}\u{69}",
        '\u{fb04}' => "\u{66}\u{66}\u{6c}",
        '\u{fb05}' => "\u{73}\u{74}",
        '\u{fb06}' => "\u{73}\u{74}",
        '\u{fb13}' => "\u{574}\u{576}",
        '\u{fb14}' => "\u{574}\u{565}",
        '\u{fb15}' => "\u{574}\u{56b}",
        '\u{fb16}' => "\u{57e}\u{576}",
        '\u{fb17}' => "\u{574}\u{56d}",
        _ => return None,
    })
}

/// NFKC-normalize, then apply full Unicode case folding.
fn nfkc_case_fold(component: &str) -> String {
    let mut folded = String::with_capacity(component.len());
    for c in component.nfkc() {
        match full_case_fold(c) {
            Some(mapping) => folded.push_str(mapping),
            None => folded.extend(c.to_lowercase()),
        }
    }
    folded
}

fn checked_label(label: &str) -> Result<(), NameCandidateError> {
    if label.is_empty() || label.len() > MAX_LABEL_BYTES || label.chars().any(char::is_control) {
        Err(NameCandidateError::Invalid(
            "source and scope must be non-empty visible labels",
        ))
    } else {
        Ok(())
    }
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

fn path_value(path: &NamePath) -> Value {
    Value::Map(vec![
        (
            text("components"),
            Value::Array(
                path.components
                    .iter()
                    .map(|component| text(component))
                    .collect(),
            ),
        ),
        (text("profile"), text(path.profile.token())),
    ])
}

fn unsigned_entries(
    name: &NamePath,
    target: &[u8],
    source: &str,
    scope: &str,
    freshness: u64,
    signer: &[u8; 32],
) -> Vec<(Value, Value)> {
    vec![
        (text("freshness"), Value::UInt(freshness)),
        (text("name"), path_value(name)),
        (text("scope"), text(scope)),
        (text("signer"), Value::Bytes(signer.to_vec())),
        (text("source"), text(source)),
        (text("target"), Value::Bytes(target.to_vec())),
        (text("v"), Value::UInt(RECORD_VERSION)),
    ]
}

fn unsigned_value(
    name: &NamePath,
    target: &[u8],
    source: &str,
    scope: &str,
    freshness: u64,
    signer: &[u8; 32],
) -> Value {
    Value::Map(unsigned_entries(
        name, target, source, scope, freshness, signer,
    ))
}

fn signature_preimage(unsigned: &[u8]) -> Vec<u8> {
    let mut preimage = Vec::with_capacity(
        NAME_CANDIDATE_DOMAIN
            .len()
            .saturating_add(1)
            .saturating_add(unsigned.len()),
    );
    preimage.extend_from_slice(NAME_CANDIDATE_DOMAIN.as_bytes());
    preimage.push(0);
    preimage.extend_from_slice(unsigned);
    preimage
}

#[cfg(test)]
mod tests {
    use super::{ComparisonProfile, NameCandidateError, NamePath};

    fn key(component: &str) -> Result<String, NameCandidateError> {
        Ok(NamePath::new([component], ComparisonProfile::NfkcCaseFold)?
            .comparison_key()
            .remove(0))
    }

    #[test]
    fn full_case_fold_expands_sharp_s() -> Result<(), NameCandidateError> {
        // The #30372 contract mismatch: lowercase mapping left `ß` alone,
        // so these caseless equivalents produced different lookup keys.
        assert_eq!(key("Straße")?, "strasse");
        assert_eq!(key("STRASSE")?, key("Straße")?);
        assert_eq!(key("STRAẞE")?, "strasse");
        Ok(())
    }

    #[test]
    fn full_case_fold_unifies_final_sigma_and_long_s() -> Result<(), NameCandidateError> {
        assert_eq!(key("ΣΣς")?, "σσσ");
        assert_eq!(key("ſecret")?, "secret");
        assert_eq!(key("ﬀ")?, "ff");
        Ok(())
    }

    #[test]
    fn full_case_fold_is_idempotent() -> Result<(), NameCandidateError> {
        for sample in ["Straße", "ΣΣς", "İstanbul", "ᏸᏹ", "ﬀect", "ǅeněk"] {
            assert_eq!(key(&key(sample)?)?, key(sample)?, "{sample}");
        }
        Ok(())
    }
}
