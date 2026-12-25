//! Level 2 pinned content-addressed dependency closure and `dep.read`
//! (IDEA-0620), and URL imports verified against their pinned hash
//! (IDEA-0297). Refs #23058.
//!
//! [`PurityLevel::L2ReproducibleWithDeps`](crate::world_caps::purity::PurityLevel)
//! means "pure, plus pinned, immutable dependencies". This module makes
//! that checkable:
//!
//! - **Full digests only.** A manifest's `[dependencies.pinned]` table maps
//!   each name to the canonical text of a full content id, as
//!   [`PinnedDeps::from_toml`] reads it. A short hash, a branch, a URL or
//!   anything else that is not a content id is refused.
//! - **Verified before guest entry.** [`PinnedDeps::verify`] fetches every
//!   dependency and checks its bytes with
//!   [`ProfileDispatch::verify_bytes`] before any guest code runs. One
//!   failure refuses the whole closure.
//! - **`dep.read` reads only the closure.** A [`DepRead`] provider serves
//!   exactly the verified bytes of the pinned dependencies, by name or by
//!   digest. It has no path to ambient blobs or live graph state.
//! - **Early cutoff.** [`VerifiedClosure::closure_key`] is a digest of the
//!   program and every pinned `(name, digest)` pair. A build whose key is
//!   unchanged can reuse its result, as in Nix.
//! - **URL imports.** A [`UrlImport`] carries its pinned content id. Its
//!   requirements count only as [`RequirementStatus::DeclaredNotChecked`]
//!   until [`UrlImport::verify`] has checked fetched bytes against that
//!   pin.

use std::collections::BTreeMap;
use std::fmt;

use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, Id};

const CLOSURE_CONTEXT: &str = "id-caps/pinned-deps/closure/v1";

/// Most pinned dependencies one manifest may declare.
pub const MAX_PINNED_DEPS: usize = 512;
/// Longest dependency name, in bytes.
pub const MAX_DEP_NAME_BYTES: usize = 128;

/// Why a closure or import was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinnedDepError {
    /// The manifest is not valid TOML, or the table has the wrong shape.
    Manifest(String),
    /// A pin is not the canonical text of a full content id.
    NotADigest {
        /// The dependency.
        name: String,
    },
    /// A name is empty, too long or has control characters.
    BadName,
    /// More than [`MAX_PINNED_DEPS`] dependencies.
    TooMany,
    /// A dependency's bytes could not be fetched.
    Missing {
        /// The dependency.
        name: String,
    },
    /// A dependency's bytes do not match its pin.
    Mismatch {
        /// The dependency.
        name: String,
    },
}

impl fmt::Display for PinnedDepError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Manifest(why) => write!(f, "bad [dependencies.pinned]: {why}"),
            Self::NotADigest { name } => write!(f, "{name}: pin is not a full content id"),
            Self::BadName => f.write_str("bad dependency name"),
            Self::TooMany => write!(f, "more than {MAX_PINNED_DEPS} pinned dependencies"),
            Self::Missing { name } => write!(f, "{name}: bytes not available"),
            Self::Mismatch { name } => write!(f, "{name}: bytes do not match the pin"),
        }
    }
}

impl std::error::Error for PinnedDepError {}

fn parse_pin(name: &str, text: &str) -> Result<ContentId, PinnedDepError> {
    match Id::parse_text(text) {
        Ok(Id::Content(id)) => Ok(id),
        _ => Err(PinnedDepError::NotADigest {
            name: name.to_owned(),
        }),
    }
}

fn check_name(name: &str) -> Result<(), PinnedDepError> {
    if name.is_empty() || name.len() > MAX_DEP_NAME_BYTES || name.chars().any(char::is_control) {
        return Err(PinnedDepError::BadName);
    }
    Ok(())
}

/// A manifest's pinned dependencies.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PinnedDeps {
    pins: BTreeMap<String, ContentId>,
}

impl PinnedDeps {
    /// Pins from name and content id pairs.
    ///
    /// # Errors
    ///
    /// [`PinnedDepError::BadName`] or [`PinnedDepError::TooMany`].
    pub fn new(
        pins: impl IntoIterator<Item = (String, ContentId)>,
    ) -> Result<Self, PinnedDepError> {
        let pins: BTreeMap<String, ContentId> = pins.into_iter().collect();
        if pins.len() > MAX_PINNED_DEPS {
            return Err(PinnedDepError::TooMany);
        }
        for name in pins.keys() {
            check_name(name)?;
        }
        Ok(Self { pins })
    }

    /// Reads `[dependencies.pinned]` from a manifest. A manifest without
    /// the table pins nothing.
    ///
    /// # Errors
    ///
    /// [`PinnedDepError`] for a malformed table or a pin that is not a
    /// full content id.
    pub fn from_toml(manifest: &str) -> Result<Self, PinnedDepError> {
        let value: toml::Table = manifest
            .parse()
            .map_err(|error: toml::de::Error| PinnedDepError::Manifest(error.to_string()))?;
        let Some(dependencies) = value.get("dependencies") else {
            return Ok(Self::default());
        };
        let Some(pinned) = dependencies.get("pinned") else {
            return Ok(Self::default());
        };
        let table = pinned
            .as_table()
            .ok_or_else(|| PinnedDepError::Manifest("pinned is not a table".to_owned()))?;
        let mut pins = Vec::new();
        for (name, pin) in table {
            let text = pin
                .as_str()
                .ok_or_else(|| PinnedDepError::NotADigest { name: name.clone() })?;
            pins.push((name.clone(), parse_pin(name, text)?));
        }
        Self::new(pins)
    }

    /// The pins, by name.
    #[must_use]
    pub const fn pins(&self) -> &BTreeMap<String, ContentId> {
        &self.pins
    }

    /// Fetches and verifies every pin before guest entry. `fetch` returns
    /// a dependency's bytes, or `None` when they are not available.
    ///
    /// # Errors
    ///
    /// [`PinnedDepError::Missing`] or [`PinnedDepError::Mismatch`] for the
    /// first dependency that fails; nothing is returned on failure.
    pub fn verify(
        &self,
        program: &ContentId,
        dispatch: &ProfileDispatch,
        mut fetch: impl FnMut(&ContentId) -> Option<Vec<u8>>,
    ) -> Result<VerifiedClosure, PinnedDepError> {
        let mut bytes = BTreeMap::new();
        for (name, pin) in &self.pins {
            let content =
                fetch(pin).ok_or_else(|| PinnedDepError::Missing { name: name.clone() })?;
            dispatch
                .verify_bytes(pin, &content)
                .map_err(|_error| PinnedDepError::Mismatch { name: name.clone() })?;
            bytes.insert(name.clone(), (*pin, content));
        }
        let mut hasher = blake3::Hasher::new_derive_key(CLOSURE_CONTEXT);
        let program_text = program.to_string();
        hasher.update(&(program_text.len() as u64).to_be_bytes());
        hasher.update(program_text.as_bytes());
        for (name, (pin, _)) in &bytes {
            let pin_text = pin.to_string();
            for part in [name.as_bytes(), pin_text.as_bytes()] {
                hasher.update(&(part.len() as u64).to_be_bytes());
                hasher.update(part);
            }
        }
        Ok(VerifiedClosure {
            closure_key: *hasher.finalize().as_bytes(),
            deps: bytes,
        })
    }
}

/// A dependency closure whose every byte was verified against its pin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedClosure {
    closure_key: [u8; 32],
    deps: BTreeMap<String, (ContentId, Vec<u8>)>,
}

impl VerifiedClosure {
    /// The early-cutoff key: unchanged program and pins, unchanged key.
    #[must_use]
    pub const fn closure_key(&self) -> &[u8; 32] {
        &self.closure_key
    }

    /// The `dep.read` provider over this closure.
    #[must_use]
    pub const fn dep_read(&self) -> DepRead<'_> {
        DepRead { closure: self }
    }
}

/// The read-only `dep.read` capability: verified pinned bytes and nothing
/// else.
#[derive(Debug, Clone, Copy)]
pub struct DepRead<'a> {
    closure: &'a VerifiedClosure,
}

impl DepRead<'_> {
    /// A pinned dependency's bytes, by name.
    #[must_use]
    pub fn by_name(&self, name: &str) -> Option<&[u8]> {
        self.closure
            .deps
            .get(name)
            .map(|(_, bytes)| bytes.as_slice())
    }

    /// A pinned dependency's bytes, by digest. A digest outside the
    /// closure is not served, even if the host holds it.
    #[must_use]
    pub fn by_digest(&self, digest: &ContentId) -> Option<&[u8]> {
        self.closure
            .deps
            .values()
            .find(|(pin, _)| pin == digest)
            .map(|(_, bytes)| bytes.as_slice())
    }
}

/// Whether a library's declared requirements have been checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequirementStatus {
    /// Declared but not yet checked: the bytes were not verified.
    DeclaredNotChecked,
    /// The bytes were verified against the pin.
    Verified,
}

/// A library imported by URL, with the hash it was pinned to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlImport {
    url: String,
    pin: ContentId,
    status: RequirementStatus,
}

impl UrlImport {
    /// An import of `url` pinned to the content id text `pin`.
    ///
    /// # Errors
    ///
    /// [`PinnedDepError::NotADigest`] when `pin` is not a full content id.
    pub fn new(url: &str, pin: &str) -> Result<Self, PinnedDepError> {
        Ok(Self {
            url: url.to_owned(),
            pin: parse_pin(url, pin)?,
            status: RequirementStatus::DeclaredNotChecked,
        })
    }

    /// The import's URL.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Whether its requirements may be treated as checked.
    #[must_use]
    pub const fn status(&self) -> RequirementStatus {
        self.status
    }

    /// Verifies fetched bytes against the pin. On a mismatch the import
    /// stays declared-not-checked.
    ///
    /// # Errors
    ///
    /// [`PinnedDepError::Mismatch`] when the bytes do not match the pin.
    pub fn verify(
        &mut self,
        dispatch: &ProfileDispatch,
        bytes: &[u8],
    ) -> Result<(), PinnedDepError> {
        dispatch
            .verify_bytes(&self.pin, bytes)
            .map_err(|_error| PinnedDepError::Mismatch {
                name: self.url.clone(),
            })?;
        self.status = RequirementStatus::Verified;
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use id_core::id_shape::HashProfile;

    use super::*;

    fn id(bytes: &[u8]) -> ContentId {
        ContentId::of_bytes(HashProfile::RawBlake3_256, bytes).unwrap()
    }

    fn manifest() -> String {
        format!(
            "[dependencies.pinned]\njson = \"{}\"\nmath = \"{}\"\n",
            id(b"json lib"),
            id(b"math lib")
        )
    }

    fn store(digest: &ContentId) -> Option<Vec<u8>> {
        [b"json lib".to_vec(), b"math lib".to_vec()]
            .into_iter()
            .find(|bytes| id(bytes) == *digest)
    }

    #[test]
    fn closure_verifies_and_serves_only_its_pins() {
        let deps = PinnedDeps::from_toml(&manifest()).unwrap();
        assert_eq!(deps.pins().len(), 2);
        let program = id(b"program");
        let closure = deps
            .verify(&program, &ProfileDispatch::default(), store)
            .unwrap();
        let read = closure.dep_read();
        assert_eq!(read.by_name("json"), Some(&b"json lib"[..]));
        assert_eq!(read.by_digest(&id(b"math lib")), Some(&b"math lib"[..]));
        assert_eq!(read.by_digest(&id(b"something else")), None);
        assert_eq!(read.by_name("missing"), None);
    }

    #[test]
    fn closure_key_changes_with_program_or_pins() {
        let deps = PinnedDeps::from_toml(&manifest()).unwrap();
        let dispatch = ProfileDispatch::default();
        let a = deps.verify(&id(b"program"), &dispatch, store).unwrap();
        let again = deps.verify(&id(b"program"), &dispatch, store).unwrap();
        assert_eq!(a.closure_key(), again.closure_key());
        let other_program = deps.verify(&id(b"program v2"), &dispatch, store).unwrap();
        assert_ne!(a.closure_key(), other_program.closure_key());
        let fewer = PinnedDeps::new([("json".to_owned(), id(b"json lib"))]).unwrap();
        let fewer = fewer.verify(&id(b"program"), &dispatch, store).unwrap();
        assert_ne!(a.closure_key(), fewer.closure_key());
    }

    #[test]
    fn bad_pins_and_bad_bytes_refuse_the_closure() {
        assert!(matches!(
            PinnedDeps::from_toml("[dependencies.pinned]\njson = \"main\"\n"),
            Err(PinnedDepError::NotADigest { .. })
        ));
        assert!(matches!(
            PinnedDeps::from_toml("[dependencies.pinned]\njson = 3\n"),
            Err(PinnedDepError::NotADigest { .. })
        ));
        assert_eq!(PinnedDeps::from_toml("").unwrap().pins().len(), 0);
        let deps = PinnedDeps::from_toml(&manifest()).unwrap();
        let dispatch = ProfileDispatch::default();
        assert_eq!(
            deps.verify(&id(b"p"), &dispatch, |_| None),
            Err(PinnedDepError::Missing {
                name: "json".to_owned()
            })
        );
        assert_eq!(
            deps.verify(&id(b"p"), &dispatch, |_| Some(b"tampered".to_vec())),
            Err(PinnedDepError::Mismatch {
                name: "json".to_owned()
            })
        );
    }

    #[test]
    fn url_imports_stay_unchecked_until_verified() {
        let pin = id(b"remote lib").to_string();
        let mut import = UrlImport::new("https://example.com/lib.roc", &pin).unwrap();
        assert_eq!(import.status(), RequirementStatus::DeclaredNotChecked);
        let dispatch = ProfileDispatch::default();
        assert!(import.verify(&dispatch, b"other bytes").is_err());
        assert_eq!(import.status(), RequirementStatus::DeclaredNotChecked);
        import.verify(&dispatch, b"remote lib").unwrap();
        assert_eq!(import.status(), RequirementStatus::Verified);
        assert!(UrlImport::new("https://example.com/x", "sha256:abc").is_err());
    }
}
