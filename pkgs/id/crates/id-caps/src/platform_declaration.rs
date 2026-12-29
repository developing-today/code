//! The platform declaration artefact (#18876, IDEA-0524): one signed,
//! versioned declaration that describes *a platform* — the artefact
//! `pkgs/id/book/research/research-platforms.md` Track D names as
//! missing ("the pieces describe *providers and apps*, and no artefact
//! yet describes *a platform* as one signed, versioned declaration an
//! app can check before it runs").
//!
//! This module generalises the provider format family of
//! [`crate::declaration`] from provider to platform, in the same shape:
//! format v1 is an ed25519 signature over a domain-separated canonical
//! encoding, epochs are forward-only, and the digest is the content
//! address other records cite. It deliberately does NOT reuse the
//! provider registry or lifecycle: admission of platforms is a later
//! slice, and this module's validator is the pure check an app (or a
//! future admission point) runs before trusting a declaration.
//!
//! Field-set decision (recorded on #18876 by lane 1811-B-GP, claim
//! 7370643915): v1 declares exactly what is enumerable today — the
//! components the platform provides and the capability expressions it
//! offers. Specializations (IDEA-0526), companion processes
//! (IDEA-0527) and performance class (IDEA-0528) are RESERVED
//! EXTENSIONS in v1, named in [`RESERVED_EXTENSIONS`] and required in
//! every v1 declaration's `reserved_extensions`, so a reader sees them
//! as not-yet-declared rather than absent-by-omission. The forward-only
//! epoch gives v2 a clean path to promote any of them to a field.

use std::collections::BTreeSet;

use ed25519_dalek::{Signature, Signer as _, SigningKey, Verifier as _};
use sha2::{Digest as _, Sha256};

use crate::declaration::{ContractVersion, ProviderIdentity};
use crate::world_caps::CATALOG;

/// The platform declaration format version this implementation reads
/// and writes. The crypto suite is named by the format version, never
/// negotiated per declaration: format 1 is ed25519 over the canonical
/// encoding defined by [`PlatformDeclaration::canonical_bytes`].
pub const PLATFORM_FORMAT_VERSION: u32 = 1;

/// Domain separator for the platform manifest canonical encoding.
/// Distinct from the provider manifest domain (`id.provider-manifest.v1`)
/// so a provider signature can never be replayed as a platform one.
const PLATFORM_MANIFEST_DOMAIN: &[u8] = b"id.platform-manifest.v1";

/// The extension families v1 reserves but does not declare. Every v1
/// declaration must name all three in its `reserved_extensions`.
pub const RESERVED_EXTENSIONS: &[&str] = &[
    "companion-processes",
    "performance-class",
    "specializations",
];

/// One signed, versioned description of a platform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformDeclaration {
    /// Declaration format version; must equal [`PLATFORM_FORMAT_VERSION`].
    pub format_version: u32,
    /// The platform's name (e.g. `gemini`). Free-form but non-empty;
    /// the identity key, not the name, is the authority.
    pub platform: String,
    /// The platform identity: the ed25519 key that signs this artefact.
    pub identity: ProviderIdentity,
    /// Forward-only epoch (the provider format's D4 rule): a later
    /// declaration for the same platform must carry a higher epoch.
    pub epoch: u64,
    /// The platform contract's version.
    pub version: ContractVersion,
    /// Issue time (unix seconds).
    pub issued_at: u64,
    /// Absolute expiry (unix seconds), if any.
    pub expires_at: Option<u64>,
    /// The components this platform provides (e.g. a TLS server, a
    /// gateway). Non-empty, no duplicates.
    pub components: Vec<String>,
    /// Capability expressions this platform offers an app, each one a
    /// name in the `world_caps` catalogue. Non-empty, no duplicates.
    pub offered_capabilities: Vec<String>,
    /// Reserved extension families; v1 requires exactly
    /// [`RESERVED_EXTENSIONS`].
    pub reserved_extensions: Vec<String>,
}

/// Canonical-encoding writer, mirroring `declaration.rs`'s `Canon`:
/// domain-separated, field-ordered, length-prefixed. Deterministic by
/// construction, which is what makes the digest a content address and
/// the signature meaningful.
struct Canon {
    buf: Vec<u8>,
}

impl Canon {
    fn new(domain: &[u8]) -> Self {
        let mut canon = Self { buf: Vec::new() };
        canon.bytes(domain);
        canon
    }

    fn bytes(&mut self, value: &[u8]) {
        self.buf
            .extend_from_slice(&(value.len() as u32).to_be_bytes());
        self.buf.extend_from_slice(value);
    }

    fn string(&mut self, value: &str) {
        self.bytes(value.as_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    fn strings(&mut self, values: &[String]) {
        self.u32(u32::try_from(values.len()).unwrap_or(u32::MAX));
        for value in values {
            self.string(value);
        }
    }
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

impl PlatformDeclaration {
    /// The canonical bytes the signature covers and the digest hashes.
    #[must_use]
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut c = Canon::new(PLATFORM_MANIFEST_DOMAIN);
        c.u32(self.format_version);
        c.string(&self.platform);
        c.bytes(&self.identity.0);
        c.u64(self.epoch);
        c.u32(self.version.major);
        c.u32(self.version.minor);
        c.u64(self.issued_at);
        match self.expires_at {
            Some(at) => {
                c.u32(1);
                c.u64(at);
            }
            None => c.u32(0),
        }
        c.strings(&self.components);
        c.strings(&self.offered_capabilities);
        c.strings(&self.reserved_extensions);
        c.buf
    }

    /// The declaration digest: the content address other records cite.
    #[must_use]
    pub fn digest(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.canonical_bytes());
        to_hex(&hasher.finalize())
    }

    /// Whether this platform offers `capability`.
    #[must_use]
    pub fn offers_capability(&self, capability: &str) -> bool {
        self.offered_capabilities
            .iter()
            .any(|offered| offered == capability)
    }

    /// Whether this platform provides `component`.
    #[must_use]
    pub fn provides_component(&self, component: &str) -> bool {
        self.components.iter().any(|item| item == component)
    }

    /// Whether this declaration is expired at `now_unix_secs` (inclusive of
    /// `expires_at`). Declarations without `expires_at` never expire.
    #[must_use]
    pub const fn is_expired_at(&self, now_unix_secs: u64) -> bool {
        match self.expires_at {
            Some(at) => now_unix_secs >= at,
            None => false,
        }
    }

    /// Number of components declared by this platform.
    #[must_use]
    pub fn component_count(&self) -> usize {
        self.components.len()
    }

    /// Number of capabilities offered by this platform.
    #[must_use]
    pub fn capability_count(&self) -> usize {
        self.offered_capabilities.len()
    }
}

/// Why a platform declaration was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlatformRefusal {
    /// The signature does not verify against the declared identity.
    BadSignature,
    /// A format version this implementation does not read.
    UnsupportedFormat(u32),
    /// A required string field is empty.
    EmptyField(&'static str),
    /// A list field is empty where the format requires entries.
    EmptyList(&'static str),
    /// A list field contains a duplicate entry.
    DuplicateEntry(String),
    /// An offered capability is not in the `world_caps` catalogue:
    /// a platform may not offer what the artefact does not contain.
    UnknownCapability(String),
    /// The reserved-extension set is not exactly [`RESERVED_EXTENSIONS`].
    ReservedExtensionsMismatch,
    /// The epoch does not advance past the previously filed one.
    EpochNotForward { previous: u64, offered: u64 },
    /// `expires_at` is not after `issued_at`.
    ExpiryNotAfterIssue,
}

impl PlatformRefusal {
    /// A stable machine-readable code for the refusal.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::BadSignature => "bad_signature",
            Self::UnsupportedFormat(_) => "unsupported_format",
            Self::EmptyField(_) => "empty_field",
            Self::EmptyList(_) => "empty_list",
            Self::DuplicateEntry(_) => "duplicate_entry",
            Self::UnknownCapability(_) => "unknown_capability",
            Self::ReservedExtensionsMismatch => "reserved_extensions_mismatch",
            Self::EpochNotForward { .. } => "epoch_not_forward",
            Self::ExpiryNotAfterIssue => "expiry_not_after_issue",
        }
    }
}

fn check_unique(values: &[String], field: &'static str) -> Result<(), PlatformRefusal> {
    if values.is_empty() {
        return Err(PlatformRefusal::EmptyList(field));
    }
    let mut seen = BTreeSet::new();
    for value in values {
        if value.trim().is_empty() {
            return Err(PlatformRefusal::EmptyField(field));
        }
        if !seen.insert(value.clone()) {
            return Err(PlatformRefusal::DuplicateEntry(value.clone()));
        }
    }
    Ok(())
}

/// Validate a platform declaration against the format rules and, when
/// `previous_epoch` is the epoch of the declaration already filed for
/// this platform, the forward-only epoch rule.
///
/// This is the pure pre-flight check: it reads no state and files
/// nothing. Signature verification is separate
/// ([`SignedPlatformDeclaration::verify_signature`]); a caller admitting
/// a declaration must run both.
pub fn validate_platform_declaration(
    declaration: &PlatformDeclaration,
    previous_epoch: Option<u64>,
) -> Result<(), PlatformRefusal> {
    if declaration.format_version != PLATFORM_FORMAT_VERSION {
        return Err(PlatformRefusal::UnsupportedFormat(
            declaration.format_version,
        ));
    }
    if declaration.platform.trim().is_empty() {
        return Err(PlatformRefusal::EmptyField("platform"));
    }
    if let Some(previous) = previous_epoch {
        if declaration.epoch <= previous {
            return Err(PlatformRefusal::EpochNotForward {
                previous,
                offered: declaration.epoch,
            });
        }
    }
    if let Some(expires) = declaration.expires_at {
        if expires <= declaration.issued_at {
            return Err(PlatformRefusal::ExpiryNotAfterIssue);
        }
    }
    check_unique(&declaration.components, "components")?;
    check_unique(&declaration.offered_capabilities, "offered_capabilities")?;
    for capability in &declaration.offered_capabilities {
        if !CATALOG.contains(&capability.as_str()) {
            return Err(PlatformRefusal::UnknownCapability(capability.clone()));
        }
    }
    let reserved: BTreeSet<&str> = declaration
        .reserved_extensions
        .iter()
        .map(String::as_str)
        .collect();
    let expected: BTreeSet<&str> = RESERVED_EXTENSIONS.iter().copied().collect();
    if reserved != expected || declaration.reserved_extensions.len() != expected.len() {
        return Err(PlatformRefusal::ReservedExtensionsMismatch);
    }
    Ok(())
}

/// A platform declaration plus its identity signature. Single-author —
/// the platform identity; no registry countersigns it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedPlatformDeclaration {
    /// The signed field set.
    pub declaration: PlatformDeclaration,
    /// Ed25519 signature over `declaration.canonical_bytes()`.
    pub signature: [u8; 64],
}

impl SignedPlatformDeclaration {
    /// Sign a declaration with the platform identity key.
    #[must_use]
    pub fn sign(declaration: PlatformDeclaration, key: &SigningKey) -> Self {
        let signature = key.sign(&declaration.canonical_bytes()).to_bytes();
        Self {
            declaration,
            signature,
        }
    }

    /// Verify the signature against the declared platform identity.
    pub fn verify_signature(&self) -> Result<(), PlatformRefusal> {
        let key = self
            .declaration
            .identity
            .verifying_key()
            .map_err(|_| PlatformRefusal::BadSignature)?;
        let signature = Signature::from_bytes(&self.signature);
        key.verify(&self.declaration.canonical_bytes(), &signature)
            .map_err(|_| PlatformRefusal::BadSignature)
    }

    /// Verify the signature AND validate the declaration (including the
    /// forward-only epoch rule when `previous_epoch` is given). This is
    /// the full admission check of this slice.
    pub fn verify_and_validate(&self, previous_epoch: Option<u64>) -> Result<(), PlatformRefusal> {
        self.verify_signature()?;
        validate_platform_declaration(&self.declaration, previous_epoch)
    }

    /// Content-addressed digest of the signed declaration.
    #[must_use]
    pub fn digest(&self) -> String {
        self.declaration.digest()
    }
}

/// The complete v1 declaration of an existing platform: `gemini`.
///
/// Components and surface are taken from `id-platform-gemini`'s own
/// header: a standalone TLS Gemini server serving pure Roc apps with
/// the fixed status-code surface (10/11 input, 20 success, 30 redirect,
/// 40 temporary failure, 51/59 not-found/bad-request, 60 client
/// certificate), plus the web-compat HTML gateway. The offered
/// capabilities are the presentation family of the `world_caps`
/// catalogue that the crate's rendering path implements
/// (`lower_semantic_gemini` / `lower_semantic_html` over the layout
/// surface).
#[must_use]
pub fn gemini_platform_declaration(
    identity: ProviderIdentity,
    epoch: u64,
    issued_at: u64,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "gemini".to_string(),
        identity,
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at,
        expires_at: None,
        components: vec!["gemini-tls-server".to_string(), "html-gateway".to_string()],
        offered_capabilities: vec![
            "layout.self".to_string(),
            "embed.slot".to_string(),
            "layout.inspect.page".to_string(),
        ],
        reserved_extensions: RESERVED_EXTENSIONS
            .iter()
            .map(|name| (*name).to_string())
            .collect(),
    }
}

/// The complete v1 declaration of the Roc world platform: `roc-world`.
///
/// Transcribed from the platform's own source,
/// `pkgs/id/examples/roc-world/platform.roc` (#18877, the #18876
/// follow-on B-HD's verdict named): the components are the modules the
/// platform header `exposes` — the surface an app program is written
/// against — and the offered capabilities are the platform's full
/// runtime provider catalog, as attested by the platform's own ABI
/// record (`pkgs/id/examples/roc-world/ABI.md`, "The runtime provider
/// catalog is:"): the one-shot requests the capability protocol module
/// (`RocCap.roc`) builds documents for — `time.now` (clock),
/// `random.u64`, `players.list` (presence), `chat.say` / `chat.history`
/// (chat), `records.read` (the records surface), `schedule.at` /
/// `schedule.cancel` (scheduled wakeups), `world.info` (world facts) —
/// plus the two subscription providers the host serves, `time.tick`
/// and `players`, which an app names in its `wants` document rather
/// than through `RocCap.roc`. (The first transcription of this
/// declaration, PR #18913, carried only the `RocCap.roc` request
/// builders and so understated the offered set by those three; the
/// #18877 roc fixture slice completed it against ABI.md.) Every
/// offered name is in the `world_caps` catalogue, as the validator
/// requires.
#[must_use]
pub fn roc_world_platform_declaration(
    identity: ProviderIdentity,
    epoch: u64,
    issued_at: u64,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "roc-world".to_string(),
        identity,
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at,
        expires_at: None,
        components: vec![
            "screen".to_string(),
            "key".to_string(),
            "roc-json".to_string(),
            "roc-grid".to_string(),
            "roc-cap".to_string(),
            "roc-text".to_string(),
            "term".to_string(),
            "ui".to_string(),
            "line".to_string(),
        ],
        offered_capabilities: vec![
            "time.now".to_string(),
            "time.tick".to_string(),
            "random.u64".to_string(),
            "players".to_string(),
            "players.list".to_string(),
            "chat.say".to_string(),
            "chat.history".to_string(),
            "records.read".to_string(),
            "schedule.at".to_string(),
            "schedule.cancel".to_string(),
            "world.info".to_string(),
        ],
        reserved_extensions: RESERVED_EXTENSIONS
            .iter()
            .map(|name| (*name).to_string())
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[7_u8; 32])
    }

    fn gemini() -> PlatformDeclaration {
        gemini_platform_declaration(
            ProviderIdentity::from_verifying_key(&key().verifying_key()),
            1,
            1_700_000_000,
        )
    }

    fn roc_world() -> PlatformDeclaration {
        roc_world_platform_declaration(
            ProviderIdentity::from_verifying_key(&key().verifying_key()),
            1,
            1_700_000_000,
        )
    }

    #[test]
    fn roc_world_declaration_validates_and_verifies() {
        let signed = SignedPlatformDeclaration::sign(roc_world(), &key());
        assert_eq!(signed.verify_and_validate(None), Ok(()));
        assert_eq!(signed.declaration.platform, "roc-world");
        assert_eq!(signed.declaration.digest(), roc_world().digest());
        assert_eq!(signed.declaration.digest().len(), 64);
        // The transcription names a different platform than gemini, so
        // the two declarations never share a content address.
        assert_ne!(signed.declaration.digest(), gemini().digest());
    }

    #[test]
    fn roc_world_surface_matches_the_platform_source() {
        // platform.roc `exposes [Screen, Key, RocJson, RocGrid, RocCap,
        // RocText, Term, Ui, Line]`, transcribed kebab-case in order.
        assert_eq!(
            roc_world().components,
            vec![
                "screen", "key", "roc-json", "roc-grid", "roc-cap", "roc-text", "term", "ui",
                "line"
            ]
        );
        // The full runtime provider catalog of ABI.md, in its table
        // order: one-shot requests plus the `time.tick` / `players`
        // subscription providers.
        assert_eq!(
            roc_world().offered_capabilities,
            vec![
                "time.now",
                "time.tick",
                "random.u64",
                "players",
                "players.list",
                "chat.say",
                "chat.history",
                "records.read",
                "schedule.at",
                "schedule.cancel",
                "world.info"
            ]
        );
    }

    #[test]
    fn gemini_declaration_validates_and_verifies() {
        let signed = SignedPlatformDeclaration::sign(gemini(), &key());
        assert_eq!(signed.verify_and_validate(None), Ok(()));
        // The digest is a stable content address for the same fields.
        assert_eq!(signed.declaration.digest(), gemini().digest());
        assert_eq!(signed.declaration.digest().len(), 64);
    }

    #[test]
    fn tampered_declaration_fails_signature() {
        let mut signed = SignedPlatformDeclaration::sign(gemini(), &key());
        signed.declaration.components.push("extra".to_string());
        assert_eq!(
            signed.verify_signature(),
            Err(PlatformRefusal::BadSignature)
        );
    }

    #[test]
    fn offered_capability_outside_catalogue_is_refused() {
        let mut declaration = gemini();
        declaration
            .offered_capabilities
            .push("teleport.anywhere".to_string());
        assert_eq!(
            validate_platform_declaration(&declaration, None),
            Err(PlatformRefusal::UnknownCapability(
                "teleport.anywhere".to_string()
            ))
        );
    }

    #[test]
    fn epoch_must_move_forward() {
        assert_eq!(
            validate_platform_declaration(&gemini(), Some(1)),
            Err(PlatformRefusal::EpochNotForward {
                previous: 1,
                offered: 1
            })
        );
        assert_eq!(validate_platform_declaration(&gemini(), Some(0)), Ok(()));
    }

    #[test]
    fn reserved_extensions_are_required_in_full() {
        let mut declaration = gemini();
        declaration.reserved_extensions.pop();
        assert_eq!(
            validate_platform_declaration(&declaration, None),
            Err(PlatformRefusal::ReservedExtensionsMismatch)
        );
    }

    #[test]
    fn duplicate_and_empty_entries_are_refused() {
        let mut declaration = gemini();
        declaration.components.push("gemini-tls-server".to_string());
        assert_eq!(
            validate_platform_declaration(&declaration, None),
            Err(PlatformRefusal::DuplicateEntry(
                "gemini-tls-server".to_string()
            ))
        );
        let mut declaration = gemini();
        declaration.components.clear();
        assert_eq!(
            validate_platform_declaration(&declaration, None),
            Err(PlatformRefusal::EmptyList("components"))
        );
    }

    #[test]
    fn declaration_query_helpers_and_expiry_checks() {
        let mut declaration = gemini();
        assert!(declaration.offers_capability("layout.self"));
        assert!(!declaration.offers_capability("time.now"));
        assert!(declaration.provides_component("gemini-tls-server"));
        assert!(!declaration.provides_component("missing-component"));
        assert_eq!(declaration.component_count(), 2);
        assert_eq!(declaration.capability_count(), 3);
        assert!(!declaration.is_expired_at(u64::MAX));

        declaration.expires_at = Some(declaration.issued_at + 60);
        assert!(!declaration.is_expired_at(declaration.issued_at + 59));
        assert!(declaration.is_expired_at(declaration.issued_at + 60));

        let key = SigningKey::from_bytes(&[7u8; 32]);
        let signed = SignedPlatformDeclaration::sign(declaration.clone(), &key);
        assert_eq!(signed.digest(), declaration.digest());
    }
}
