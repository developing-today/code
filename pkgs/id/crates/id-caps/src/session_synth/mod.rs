//! Exact session capability synthesis, canonical pre-flight manifests, and
//! built-in surface platform declarations (`IDEA-0535`, `IDEA-0536`,
//! `IDEA-0579`, `IDEA-0452`/`IDEA-0539` runtime wiring).
//!
//! This module compiles unconditionally under `id-caps --no-default-features`
//! so every downstream transport (`id-cli`, `id-web`, `id-platform-gemini`,
//! `id-worlds`) shares one single deterministic evaluator, canonical CBOR/JSON
//! representation, domain-separated BLAKE3 digest, and torsion-free Ed25519
//! signature verification without introducing any new crate dependencies.

pub mod manifest;
pub mod platforms;
pub mod synth;
pub mod wire_serde;

#[cfg(test)]
mod tests;

use std::fmt;

pub use manifest::{
    ManifestSignature, SessionAgreementSummary, StorageAccessMode, StorageScopeKind,
    StorageScopePolicy, WorldPreflightManifest,
};
pub use platforms::{
    BuiltinSurface, all_builtin_surface_declarations, cli_terminal_platform_declaration,
    default_surface_identity, gemini_surface_platform_declaration, gopher_platform_declaration,
    platform_aliases_match, verify_all_builtin_surfaces_conformance, web_html_platform_declaration,
    web_wasm_platform_declaration, world_session_platform_declaration,
};
pub use synth::{
    SessionSynthOutcome, SessionSynthRequest, SessionSynthesisReceipt, SynthVerdict,
    WorkspacePurityCheckInput, capture_parity_snapshot_with_aliases,
    evaluate_specializations_with_aliases, intersect_offer_sets, narrow_client_offers,
    synthesize_session_caps, verify_synthesis_symmetry,
};
pub use wire_serde::{
    AgreementDiffWire, ApprovalDecisionWire, CapDiffWire, CapExprToml, CapOfferSetWire,
    CapRequirementsToml, ConsentTriggerWire, ContractVersionWire, OptionalClauseToml,
    PlatformDeclarationWire,
};

use crate::world_caps::PurityLevel;

/// Schema version of [`WorldPreflightManifest`].
pub const WORLD_PREFLIGHT_SCHEMA_VERSION: u32 = 1;

/// Wire protocol version advertised in [`WorldPreflightManifest`].
pub const PREFLIGHT_PROTOCOL_VERSION: u32 = 1;

/// Authoritative HTTP / Gemini media type for serialized pre-flight manifests.
pub const PREFLIGHT_MEDIA_TYPE: &str = "application/vnd.id.preflight+json; version=1";

/// Maximum serialized byte size accepted for a [`WorldPreflightManifest`] (256 KiB).
pub const MAX_PREFLIGHT_MANIFEST_BYTES: usize = 256 * 1024;

/// Maximum number of supported platforms or embedded declarations per manifest.
pub const MAX_PLATFORMS_PER_MANIFEST: usize = 32;

/// Maximum UTF-8 byte length for a `world_id` label.
pub const MAX_WORLD_ID_BYTES: usize = 128;

/// Maximum UTF-8 byte length for a `release_digest` label.
pub const MAX_RELEASE_DIGEST_BYTES: usize = 128;

/// Track D §4.3 compound exfiltration warning identifier emitted whenever
/// `per-user` filesystem access and outbound `http.fetch` co-occur.
pub const COMPOUND_EXFIL_USER_FS_PLUS_HTTP: &str = "compound.exfiltration.user_fs_plus_http";

/// Disjoint NUL-terminated domain tag for [`WorldPreflightManifest`] BLAKE3 digests.
pub const PREFLIGHT_MANIFEST_DIGEST_DOMAIN: &[u8] =
    b"id.session-synth.preflight-manifest.digest.v1\0";

/// Disjoint NUL-terminated domain tag for [`WorldPreflightManifest`] Ed25519 signatures.
pub const PREFLIGHT_MANIFEST_SIGNING_DOMAIN: &[u8] =
    b"id.session-synth.preflight-manifest.sign.v1\0";

/// Disjoint NUL-terminated domain tag for server capability bundle receipts.
pub const SESSION_BUNDLE_DIGEST_DOMAIN: &[u8] = b"id.session-synth.bundle-receipt.digest.v1\0";

/// Disjoint NUL-terminated domain tag for [`SessionSynthesisReceipt`] digests.
pub const SESSION_RECEIPT_DIGEST_DOMAIN: &[u8] = b"id.session-synth.receipt.digest.v1\0";

/// Disjoint NUL-terminated domain tag for [`StorageScopePolicy`] partition digests.
pub const SESSION_STORAGE_SCOPE_DOMAIN: &[u8] = b"id.session-synth.storage-scope.v1\0";

/// Test-only probe capability name that must always fail closed.
pub(crate) const TEST_PROBE_NAME: &str = "RegistryProbe";

/// Errors produced when building, encoding, decoding, or validating a
/// [`WorldPreflightManifest`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreflightManifestError {
    /// Unsupported schema or protocol version.
    UnsupportedVersion {
        /// Field name (`schema_version` or `protocol_version`).
        field: &'static str,
        /// Observed version value.
        found: u32,
        /// Expected version value.
        expected: u32,
    },
    /// Invalid, empty, oversized, or control-character-bearing label.
    InvalidField {
        /// Field name.
        field: &'static str,
        /// Diagnostic detail.
        detail: String,
    },
    /// `portable_core` did not equal `semantic/1`.
    UnsupportedPortableCore(String),
    /// `supported_platforms` or `platform_declarations` exceeded the bound or was uncanonical.
    InvalidPlatformList(String),
    /// Capability requirements document failed parsing or validation.
    InvalidRequirements(String),
    /// Capability name was unregistered, a wildcard (`*`), `<unknown>`, or `RegistryProbe`.
    DisallowedCapability {
        /// Context where the capability appeared.
        context: &'static str,
        /// Offending capability name.
        capability: String,
    },
    /// Specialization manifest failed validation.
    InvalidSpecializations(String),
    /// Declared `highest_divergence` disagreed with the recomputed maximum over `specializations`.
    HighestDivergenceMismatch {
        /// Claimed divergence in the manifest.
        claimed: crate::specialization::DivergenceSeverity,
        /// Recomputed maximum divergence.
        expected: crate::specialization::DivergenceSeverity,
    },
    /// Embedded `PlatformDeclaration` failed validation.
    InvalidPlatformDeclaration(String),
    /// Encoded payload exceeded [`MAX_PREFLIGHT_MANIFEST_BYTES`].
    PayloadTooLarge {
        /// Observed byte count.
        bytes: usize,
        /// Allowed byte ceiling.
        max: usize,
    },
    /// Canonical CBOR encoding or decoding error.
    Cbor(String),
    /// Canonical JSON encoding or decoding error.
    Json(String),
    /// Recomputed BLAKE3 `manifest_digest` disagreed with the claimed digest.
    DigestMismatch {
        /// Claimed digest hex.
        claimed: String,
        /// Recomputed digest hex.
        expected: String,
    },
    /// Signature verification was requested on an unsigned manifest.
    SignatureMissing,
    /// Signer public key was invalid or small-order (torsion-infected).
    WeakOrInvalidPublicKey(String),
    /// Ed25519 signature failed strict non-malleable verification.
    InvalidSignature(String),
}

impl fmt::Display for PreflightManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion {
                field,
                found,
                expected,
            } => write!(f, "unsupported {field} {found} (expected {expected})"),
            Self::InvalidField { field, detail } => write!(f, "invalid `{field}`: {detail}"),
            Self::UnsupportedPortableCore(core) => {
                write!(f, "unsupported portable_core `{core}`")
            }
            Self::InvalidPlatformList(detail) => write!(f, "invalid platform list: {detail}"),
            Self::InvalidRequirements(detail) => {
                write!(f, "invalid capability requirements: {detail}")
            }
            Self::DisallowedCapability {
                context,
                capability,
            } => write!(f, "disallowed capability `{capability}` in {context}"),
            Self::InvalidSpecializations(detail) => {
                write!(f, "invalid specializations: {detail}")
            }
            Self::HighestDivergenceMismatch { claimed, expected } => write!(
                f,
                "highest_divergence spoofed: claimed {}, expected {}",
                claimed.wire_name(),
                expected.wire_name()
            ),
            Self::InvalidPlatformDeclaration(detail) => {
                write!(f, "invalid embedded platform declaration: {detail}")
            }
            Self::PayloadTooLarge { bytes, max } => {
                write!(f, "preflight manifest payload {bytes} bytes exceeds {max}")
            }
            Self::Cbor(detail) => write!(f, "canonical CBOR error: {detail}"),
            Self::Json(detail) => write!(f, "canonical JSON error: {detail}"),
            Self::DigestMismatch { claimed, expected } => {
                write!(
                    f,
                    "manifest_digest mismatch: claimed {claimed}, expected {expected}"
                )
            }
            Self::SignatureMissing => write!(f, "preflight manifest is not signed"),
            Self::WeakOrInvalidPublicKey(detail) => {
                write!(f, "weak or invalid signer public key: {detail}")
            }
            Self::InvalidSignature(detail) => write!(f, "invalid manifest signature: {detail}"),
        }
    }
}

impl std::error::Error for PreflightManifestError {}

/// Errors returned by [`intersect_offer_sets`], [`narrow_client_offers`],
/// [`synthesize_session_caps`], and [`verify_synthesis_symmetry`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionSynthError {
    /// Underlying pre-flight manifest failed validation.
    InvalidManifest(PreflightManifestError),
    /// Supplied client platform declaration failed validation.
    InvalidClientPlatform(String),
    /// Capability name was unregistered, wildcard, `<unknown>`, or `RegistryProbe`.
    DisallowedCapability {
        /// Context where the disallowed capability appeared.
        context: &'static str,
        /// Offending capability name.
        capability: String,
    },
    /// Parameter intersection or narrowing failed closed.
    ParameterIntersection {
        /// Capability name.
        cap: String,
        /// Parameter key name.
        param: String,
        /// Failure detail.
        detail: String,
    },
    /// Client parameter ceiling attempted to introduce a capability absent from
    /// `client_platform.offered_capabilities`.
    ClientOfferWidening {
        /// Capability absent from `client_platform`.
        cap: String,
    },
    /// Derived purity level of the granted capability set exceeded the manifest's
    /// declared `purity_level`.
    PurityCeilingExceeded {
        /// Purity level declared by the world manifest.
        declared: PurityLevel,
        /// Derived purity level of the granted capability set.
        derived: PurityLevel,
    },
    /// Server and client synthesis outcomes disagreed (`IDEA-0536` symmetry breach).
    SymmetryMismatch(String),
}

impl fmt::Display for SessionSynthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidManifest(err) => write!(f, "invalid preflight manifest: {err}"),
            Self::InvalidClientPlatform(detail) => {
                write!(f, "invalid client platform declaration: {detail}")
            }
            Self::DisallowedCapability {
                context,
                capability,
            } => write!(f, "disallowed capability `{capability}` in {context}"),
            Self::ParameterIntersection { cap, param, detail } => {
                write!(
                    f,
                    "parameter intersection failed for `{cap}.{param}`: {detail}"
                )
            }
            Self::ClientOfferWidening { cap } => write!(
                f,
                "client parameter ceiling attempted to widen unoffered capability `{cap}`"
            ),
            Self::PurityCeilingExceeded { declared, derived } => write!(
                f,
                "derived granted purity `{}` exceeds manifest declared purity `{}`",
                derived.wire_name(),
                declared.wire_name()
            ),
            Self::SymmetryMismatch(detail) => {
                write!(f, "client/server synthesis symmetry mismatch: {detail}")
            }
        }
    }
}

impl std::error::Error for SessionSynthError {}

impl From<PreflightManifestError> for SessionSynthError {
    fn from(value: PreflightManifestError) -> Self {
        Self::InvalidManifest(value)
    }
}

/// Constant-time 32-byte digest comparison.
#[must_use]
pub fn ct_eq_32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for (lhs, rhs) in a.iter().zip(b.iter()) {
        diff |= lhs ^ rhs;
    }
    diff == 0
}

/// Validate a bounded, non-empty, non-whitespace-only, control- and line-separator-free label.
pub fn validate_bounded_label(
    value: &str,
    field: &'static str,
    max_bytes: usize,
) -> Result<(), PreflightManifestError> {
    if value.trim().is_empty() {
        return Err(PreflightManifestError::InvalidField {
            field,
            detail: "must be non-empty and not whitespace-only".to_owned(),
        });
    }
    if value != value.trim() {
        return Err(PreflightManifestError::InvalidField {
            field,
            detail: "must not have leading or trailing whitespace".to_owned(),
        });
    }
    if value.len() > max_bytes {
        return Err(PreflightManifestError::InvalidField {
            field,
            detail: format!("byte length {} exceeds limit {max_bytes}", value.len()),
        });
    }
    if value
        .chars()
        .any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}')
    {
        return Err(PreflightManifestError::InvalidField {
            field,
            detail: "must not contain NUL, control characters, or line separators".to_owned(),
        });
    }
    Ok(())
}

/// Encode bytes as lowercase hexadecimal.
#[must_use]
pub fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Decode a lowercase 64-character hexadecimal string into 32 bytes.
pub fn hex_decode_32(raw: &str, field: &'static str) -> Result<[u8; 32], PreflightManifestError> {
    let bytes = hex_decode_exact(raw, 32, field)?;
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    Ok(out)
}

/// Decode a lowercase 128-character hexadecimal string into 64 bytes.
pub fn hex_decode_64(raw: &str, field: &'static str) -> Result<[u8; 64], PreflightManifestError> {
    let bytes = hex_decode_exact(raw, 64, field)?;
    let mut out = [0u8; 64];
    out.copy_from_slice(&bytes);
    Ok(out)
}

fn hex_decode_exact(
    raw: &str,
    expected_bytes: usize,
    field: &'static str,
) -> Result<Vec<u8>, PreflightManifestError> {
    let expected_chars = expected_bytes * 2;
    if raw.len() != expected_chars {
        return Err(PreflightManifestError::InvalidField {
            field,
            detail: format!(
                "expected {expected_chars} lowercase hex characters, got {}",
                raw.len()
            ),
        });
    }
    let mut out = Vec::with_capacity(expected_bytes);
    let raw_bytes = raw.as_bytes();
    let mut idx = 0usize;
    while idx < raw_bytes.len() {
        let hi = decode_lower_nibble(raw_bytes[idx], field)?;
        let lo = decode_lower_nibble(raw_bytes[idx + 1], field)?;
        out.push((hi << 4) | lo);
        idx += 2;
    }
    Ok(out)
}

fn decode_lower_nibble(byte: u8, field: &'static str) -> Result<u8, PreflightManifestError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        _ => Err(PreflightManifestError::InvalidField {
            field,
            detail: "contains non-lowercase-hex character".to_owned(),
        }),
    }
}
