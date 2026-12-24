//! Canonical pre-flight world manifest (`WorldPreflightManifest`) and storage scope policies.
//!
//! Provides deterministic BLAKE3 content addressing, torsion-free Ed25519
//! signing/verification, RFC 9110 `ETag`/`If-None-Match` helpers, and Track D
//! §2.5 Parity Card rendering (`IDEA-0535`, `IDEA-0536`, `IDEA-0579`).

use std::collections::BTreeSet;
use std::fmt::Write as _;

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value as CborValue, decode_canonical, encode_canonical};
use id_core::jini_lease::{LeaseError, verify_ed25519_strict, verify_lease_public_key};
use id_core::json_unique::parse_json_without_duplicate_keys;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::cap_expr::{CapOfferSet, CapRequirementsDoc, collect_referenced_caps};
use crate::platform_declaration::{PlatformDeclaration, validate_platform_declaration};
use crate::specialization::{
    DivergenceSeverity, PORTABLE_CORE_SEMANTIC_V1, SpecializationManifest, validate_specializations,
};
use crate::world_caps::{ProviderRegistry, PurityLevel, UNKNOWN_CAP_USAGE_KEY};

use super::synth::evaluate_specializations_with_aliases;
use super::wire_serde::{
    CapOfferSetWire, CapRequirementsToml, PlatformDeclarationWire, cbor_to_map, cbor_to_text,
    cbor_to_u32, cbor_to_u64, ensure_allowed_keys, offer_set_from_cbor, offer_set_to_cbor,
    parse_divergence_severity, platform_decl_from_cbor, platform_decl_to_cbor, req_key,
    requirements_from_cbor, requirements_to_cbor, specializations_from_cbor,
    specializations_to_cbor, strings_from_cbor, strings_to_cbor,
};
use super::{
    MAX_PLATFORMS_PER_MANIFEST, MAX_PREFLIGHT_MANIFEST_BYTES, MAX_RELEASE_DIGEST_BYTES,
    MAX_WORLD_ID_BYTES, PREFLIGHT_MANIFEST_DIGEST_DOMAIN, PREFLIGHT_MANIFEST_SIGNING_DOMAIN,
    PREFLIGHT_PROTOCOL_VERSION, PreflightManifestError, SESSION_STORAGE_SCOPE_DOMAIN,
    TEST_PROBE_NAME, WORLD_PREFLIGHT_SCHEMA_VERSION, ct_eq_32, hex_decode_32, hex_decode_64,
    hex_encode, validate_bounded_label,
};

/// Ordered filesystem / storage isolation scope (`IDEA-0535`, Track D §4.2).
///
/// Ordering: `PerWorldUser < PerWorld < PerUser`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StorageScopeKind {
    /// Partitioned strictly per `(world_id, user_pk)` pair (narrowest).
    PerWorldUser,
    /// Shared across participants within a single `world_id`.
    PerWorld,
    /// User-scoped storage shared across worlds (widest; exfiltration-sensitive).
    PerUser,
}

impl StorageScopeKind {
    /// Stable kebab-case wire name.
    #[must_use]
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::PerWorldUser => "per-world-user",
            Self::PerWorld => "per-world",
            Self::PerUser => "per-user",
        }
    }

    /// Parse a kebab-case storage scope string.
    #[must_use]
    pub fn from_wire_name(raw: &str) -> Option<Self> {
        match raw {
            "per-world-user" => Some(Self::PerWorldUser),
            "per-world" => Some(Self::PerWorld),
            "per-user" => Some(Self::PerUser),
            _ => None,
        }
    }
}

/// Ordered filesystem / storage access mode (`Ro < Rw`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StorageAccessMode {
    /// Read-only access (narrower).
    Ro,
    /// Read-write access (wider).
    Rw,
}

impl StorageAccessMode {
    /// Stable kebab-case wire name.
    #[must_use]
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Ro => "ro",
            Self::Rw => "rw",
        }
    }

    /// Parse a kebab-case storage access mode string.
    #[must_use]
    pub fn from_wire_name(raw: &str) -> Option<Self> {
        match raw {
            "ro" => Some(Self::Ro),
            "rw" => Some(Self::Rw),
            _ => None,
        }
    }
}

/// Disclosed storage scope ceiling and user-facing disclosure policy (`IDEA-0535`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StorageScopePolicy {
    /// Partitioning scope (`per-world-user`, `per-world`, or `per-user`).
    pub scope: StorageScopeKind,
    /// Access mode (`ro` or `rw`).
    pub mode: StorageAccessMode,
    /// Optional byte ceiling for scoped storage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<u64>,
    /// Optional file-count ceiling for scoped storage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_files: Option<u64>,
    /// Human-readable disclosure text shown prior to connecting.
    pub disclosure: String,
}

impl StorageScopePolicy {
    /// Construct a [`StorageScopePolicy`] with a deterministic Track D §4.2
    /// disclosure string.
    #[must_use]
    pub fn new(
        scope: StorageScopeKind,
        mode: StorageAccessMode,
        max_bytes: Option<u64>,
        max_files: Option<u64>,
    ) -> Self {
        let mut policy = Self {
            scope,
            mode,
            max_bytes,
            max_files,
            disclosure: String::new(),
        };
        policy.disclosure = policy.default_disclosure();
        policy
    }

    /// Deterministic human-readable disclosure string (Track D §4.2).
    #[must_use]
    pub fn default_disclosure(&self) -> String {
        let scope_desc = match self.scope {
            StorageScopeKind::PerWorldUser => "isolated to this world and user",
            StorageScopeKind::PerWorld => "shared within this world",
            StorageScopeKind::PerUser => "shared across worlds for this user",
        };
        let mode_desc = match self.mode {
            StorageAccessMode::Ro => "read-only",
            StorageAccessMode::Rw => "read-write",
        };
        let mut out = format!(
            "storage scope {} ({}, {})",
            self.scope.wire_name(),
            scope_desc,
            mode_desc
        );
        if let Some(bytes) = self.max_bytes {
            let _ = write!(out, ", max_bytes={bytes}");
        }
        if let Some(files) = self.max_files {
            let _ = write!(out, ", max_files={files}");
        }
        out
    }

    /// Narrow two storage scope policies by taking the lattice meet on every
    /// dimension (`min(scope)`, `min(mode)`, `min(max_bytes)`, `min(max_files)`).
    #[must_use]
    pub fn narrow(&self, other: &Self) -> Self {
        let scope = self.scope.min(other.scope);
        let mode = self.mode.min(other.mode);
        let max_bytes = match (self.max_bytes, other.max_bytes) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let max_files = match (self.max_files, other.max_files) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        Self::new(scope, mode, max_bytes, max_files)
    }

    /// Derive a domain-separated BLAKE3 storage partition digest for
    /// `(world_id, user_pk)` using [`SESSION_STORAGE_SCOPE_DOMAIN`].
    #[must_use]
    pub fn partition_digest(&self, world_id: &str, user_pk: &[u8; 32]) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(SESSION_STORAGE_SCOPE_DOMAIN);
        let scope_name = self.scope.wire_name().as_bytes();
        let mode_name = self.mode.wire_name().as_bytes();
        hasher.update(&(scope_name.len() as u64).to_be_bytes());
        hasher.update(scope_name);
        hasher.update(&(mode_name.len() as u64).to_be_bytes());
        hasher.update(mode_name);
        match self.scope {
            StorageScopeKind::PerWorldUser => {
                hasher.update(&(world_id.len() as u64).to_be_bytes());
                hasher.update(world_id.as_bytes());
                hasher.update(user_pk);
            }
            StorageScopeKind::PerWorld => {
                hasher.update(&(world_id.len() as u64).to_be_bytes());
                hasher.update(world_id.as_bytes());
            }
            StorageScopeKind::PerUser => {
                hasher.update(user_pk);
            }
        }
        *hasher.finalize().as_bytes()
    }
}

/// Concise pre-connect agreement summary embedded in [`WorldPreflightManifest`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionAgreementSummary {
    /// Sorted unique capabilities referenced by `requirements.required`.
    pub required_caps: Vec<String>,
    /// Optional clause IDs in declaration order.
    pub optional_clause_ids: Vec<String>,
    /// Declared default purity level of the world.
    pub default_purity_level: PurityLevel,
    /// Disclosed storage scope ceiling, if configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_scope: Option<StorageScopePolicy>,
}

/// Torsion-free Ed25519 signature over a [`WorldPreflightManifest`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestSignature {
    /// 64-character lowercase hex Ed25519 verifying key (must be prime-order).
    pub signer_pk_hex: String,
    /// 128-character lowercase hex non-malleable Ed25519 signature.
    pub signature_hex: String,
}

/// Canonical, content-addressed, read-only pre-flight world manifest.
///
/// Served across HTTP (`GET /.well-known/id/world/{world_id}/preflight`),
/// `/id-world/1` (`preflight_query` -> `preflight_manifest`), CLI
/// (`id world join`), and Gemini (`/.id-preflight.json`) (`IDEA-0535`,
/// `IDEA-0536`, `IDEA-0579`). Contains zero `"seed"` keys anywhere in its schema.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldPreflightManifest {
    /// Manifest schema version (must equal [`WORLD_PREFLIGHT_SCHEMA_VERSION`] = `1`).
    pub schema_version: u32,
    /// Protocol version (must equal [`PREFLIGHT_PROTOCOL_VERSION`] = `1`).
    pub protocol_version: u32,
    /// Stable world or app identifier (`1..=MAX_WORLD_ID_BYTES`).
    pub world_id: String,
    /// Content-addressed release or module digest (`1..=MAX_RELEASE_DIGEST_BYTES`).
    pub release_digest: String,
    /// Portable core identifier (`semantic/1`).
    pub portable_core: String,
    /// Declared upper-bound purity level of this world.
    pub purity_level: PurityLevel,
    /// Canonically sorted, deduplicated supported platform identifiers.
    pub supported_platforms: Vec<String>,
    /// Maximum [`DivergenceSeverity`] across `specializations` (`CosmeticOnly` if absent).
    pub highest_divergence: DivergenceSeverity,
    /// Capability requirements expression document.
    pub requirements: CapRequirementsToml,
    /// Host/world capability ceiling with parameter ceilings.
    pub host_ceiling: CapOfferSetWire,
    /// Optional platform specialization manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specializations: Option<SpecializationManifest>,
    /// Optional embedded platform declarations (sorted by platform name).
    #[serde(default)]
    pub platform_declarations: Vec<PlatformDeclarationWire>,
    /// Optional disclosed storage scope ceiling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_scope: Option<StorageScopePolicy>,
    /// Deterministic pre-connect summary derived from the manifest body.
    pub summary: SessionAgreementSummary,
    /// 64-character lowercase hex BLAKE3 digest over
    /// `PREFLIGHT_MANIFEST_DIGEST_DOMAIN || canonical_body_cbor`.
    pub manifest_digest: String,
    /// Optional Ed25519 signature over
    /// `PREFLIGHT_MANIFEST_SIGNING_DOMAIN || canonical_body_cbor`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<ManifestSignature>,
}

impl WorldPreflightManifest {
    /// Build, validate, and content-address a [`WorldPreflightManifest`].
    pub fn build(
        world_id: impl Into<String>,
        release_digest: impl Into<String>,
        purity_level: PurityLevel,
        supported_platforms: Vec<String>,
        requirements: &CapRequirementsDoc,
        host_ceiling: &CapOfferSet,
        specializations: Option<SpecializationManifest>,
        platform_declarations: Vec<PlatformDeclaration>,
        storage_scope: Option<StorageScopePolicy>,
        registry: &ProviderRegistry,
    ) -> Result<Self, PreflightManifestError> {
        let mut platforms: Vec<String> = supported_platforms;
        platforms.sort();
        platforms.dedup();

        let mut specializations = specializations;
        if let Some(ref mut spec) = specializations {
            canonicalize_specializations(spec);
        }

        let highest_divergence = compute_highest_divergence(specializations.as_ref());

        let mut decl_wires: Vec<PlatformDeclarationWire> = platform_declarations
            .into_iter()
            .map(|decl| PlatformDeclarationWire::from_declaration(&decl))
            .collect();
        decl_wires.sort_by(|a, b| a.platform.cmp(&b.platform));

        let required_caps: Vec<String> = collect_referenced_caps(&requirements.required)
            .into_iter()
            .collect();
        let optional_clause_ids: Vec<String> = requirements
            .optional
            .iter()
            .map(|clause| clause.id.clone())
            .collect();

        let summary = SessionAgreementSummary {
            required_caps,
            optional_clause_ids,
            default_purity_level: purity_level,
            storage_scope: storage_scope.clone(),
        };

        let mut manifest = Self {
            schema_version: WORLD_PREFLIGHT_SCHEMA_VERSION,
            protocol_version: PREFLIGHT_PROTOCOL_VERSION,
            world_id: world_id.into(),
            release_digest: release_digest.into(),
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            purity_level,
            supported_platforms: platforms,
            highest_divergence,
            requirements: CapRequirementsToml::from_requirements_doc(requirements),
            host_ceiling: CapOfferSetWire::from_offer_set(host_ceiling),
            specializations,
            platform_declarations: decl_wires,
            storage_scope,
            summary,
            manifest_digest: String::new(),
            signature: None,
        };

        let digest = manifest.recompute_digest()?;
        manifest.manifest_digest = hex_encode(&digest);
        manifest.validate(registry)?;
        Ok(manifest)
    }

    /// Encode the canonical CBOR body covered by `manifest_digest` and `signature`.
    pub fn canonical_body_cbor(&self) -> Result<Vec<u8>, PreflightManifestError> {
        let req_doc = self
            .requirements
            .to_requirements_doc()
            .map_err(|err| PreflightManifestError::InvalidRequirements(err.to_string()))?;
        let val = self.body_to_cbor_value(&req_doc);
        let bytes =
            encode_canonical(&val).map_err(|err| PreflightManifestError::Cbor(err.to_string()))?;
        if bytes.len() > MAX_PREFLIGHT_MANIFEST_BYTES {
            return Err(PreflightManifestError::PayloadTooLarge {
                bytes: bytes.len(),
                max: MAX_PREFLIGHT_MANIFEST_BYTES,
            });
        }
        Ok(bytes)
    }

    fn body_to_cbor_value(&self, req_doc: &CapRequirementsDoc) -> CborValue {
        CborValue::Map(vec![
            (
                CborValue::Text("schema_version".to_owned()),
                CborValue::UInt(u64::from(self.schema_version)),
            ),
            (
                CborValue::Text("protocol_version".to_owned()),
                CborValue::UInt(u64::from(self.protocol_version)),
            ),
            (
                CborValue::Text("world_id".to_owned()),
                CborValue::Text(self.world_id.clone()),
            ),
            (
                CborValue::Text("release_digest".to_owned()),
                CborValue::Text(self.release_digest.clone()),
            ),
            (
                CborValue::Text("portable_core".to_owned()),
                CborValue::Text(self.portable_core.clone()),
            ),
            (
                CborValue::Text("purity_level".to_owned()),
                CborValue::Text(self.purity_level.wire_name().to_owned()),
            ),
            (
                CborValue::Text("supported_platforms".to_owned()),
                strings_to_cbor(&self.supported_platforms),
            ),
            (
                CborValue::Text("highest_divergence".to_owned()),
                CborValue::Text(self.highest_divergence.wire_name().to_owned()),
            ),
            (
                CborValue::Text("requirements".to_owned()),
                requirements_to_cbor(req_doc),
            ),
            (
                CborValue::Text("host_ceiling".to_owned()),
                offer_set_to_cbor(&self.host_ceiling),
            ),
            (
                CborValue::Text("specializations".to_owned()),
                match &self.specializations {
                    Some(spec) => specializations_to_cbor(spec),
                    None => CborValue::Null,
                },
            ),
            (
                CborValue::Text("platform_declarations".to_owned()),
                CborValue::Array(
                    self.platform_declarations
                        .iter()
                        .map(platform_decl_to_cbor)
                        .collect(),
                ),
            ),
            (
                CborValue::Text("storage_scope".to_owned()),
                match &self.storage_scope {
                    Some(scope) => storage_scope_to_cbor(scope),
                    None => CborValue::Null,
                },
            ),
            (
                CborValue::Text("summary".to_owned()),
                summary_to_cbor(&self.summary),
            ),
        ])
    }

    /// Recompute the domain-separated BLAKE3 digest over `canonical_body_cbor()`.
    pub fn recompute_digest(&self) -> Result<[u8; 32], PreflightManifestError> {
        let body = self.canonical_body_cbor()?;
        let mut hasher = blake3::Hasher::new();
        hasher.update(PREFLIGHT_MANIFEST_DIGEST_DOMAIN);
        hasher.update(&body);
        Ok(*hasher.finalize().as_bytes())
    }

    /// Lowercase 64-character hex BLAKE3 digest stored on this manifest.
    #[must_use]
    pub fn manifest_digest_hex(&self) -> &str {
        &self.manifest_digest
    }

    /// Parse `manifest_digest` as a 32-byte array.
    pub fn manifest_digest_bytes(&self) -> Result<[u8; 32], PreflightManifestError> {
        hex_decode_32(&self.manifest_digest, "manifest_digest")
    }

    /// Verify in constant time (`ct_eq_32`) that `manifest_digest` equals the
    /// recomputed BLAKE3 digest over `canonical_body_cbor()`.
    pub fn verify_digest(&self) -> Result<(), PreflightManifestError> {
        let claimed = self.manifest_digest_bytes()?;
        let expected = self.recompute_digest()?;
        if !ct_eq_32(&claimed, &expected) {
            return Err(PreflightManifestError::DigestMismatch {
                claimed: self.manifest_digest.clone(),
                expected: hex_encode(&expected),
            });
        }
        Ok(())
    }

    /// Sign this manifest using Ed25519 over
    /// `PREFLIGHT_MANIFEST_SIGNING_DOMAIN || canonical_body_cbor()`.
    pub fn sign(&mut self, signing_key: &SigningKey) -> Result<(), PreflightManifestError> {
        let pk_bytes = signing_key.verifying_key().to_bytes();
        verify_lease_public_key(&pk_bytes, "signer_pk").map_err(|err| match err {
            LeaseError::WeakKey { field } | LeaseError::InvalidPublicKey { field } => {
                PreflightManifestError::WeakOrInvalidPublicKey(field.to_owned())
            }
            other => PreflightManifestError::WeakOrInvalidPublicKey(other.to_string()),
        })?;
        let preimage = self.signing_preimage()?;
        let sig = signing_key.sign(&preimage).to_bytes();
        self.signature = Some(ManifestSignature {
            signer_pk_hex: hex_encode(&pk_bytes),
            signature_hex: hex_encode(&sig),
        });
        Ok(())
    }

    /// Verify the attached Ed25519 signature using torsion-free, non-malleable
    /// verification (`verify_lease_public_key` + `verify_ed25519_strict`).
    pub fn verify_signature(&self) -> Result<(), PreflightManifestError> {
        let Some(sig) = &self.signature else {
            return Err(PreflightManifestError::SignatureMissing);
        };
        let pk_bytes = hex_decode_32(&sig.signer_pk_hex, "signature.signer_pk_hex")?;
        let sig_bytes = hex_decode_64(&sig.signature_hex, "signature.signature_hex")?;
        let preimage = self.signing_preimage()?;
        verify_ed25519_strict(&pk_bytes, "signature.signer_pk_hex", &preimage, &sig_bytes).map_err(
            |err| match err {
                LeaseError::WeakKey { field } | LeaseError::InvalidPublicKey { field } => {
                    PreflightManifestError::WeakOrInvalidPublicKey(field.to_owned())
                }
                other => PreflightManifestError::InvalidSignature(other.to_string()),
            },
        )
    }

    fn signing_preimage(&self) -> Result<Vec<u8>, PreflightManifestError> {
        let body = self.canonical_body_cbor()?;
        let mut preimage = Vec::with_capacity(PREFLIGHT_MANIFEST_SIGNING_DOMAIN.len() + body.len());
        preimage.extend_from_slice(PREFLIGHT_MANIFEST_SIGNING_DOMAIN);
        preimage.extend_from_slice(&body);
        Ok(preimage)
    }

    /// Full fail-closed validation against `registry`: version, bounded labels,
    /// `semantic/1`, sorted unique platforms, registry-gated capabilities,
    /// specialization & anti-spoofing `highest_divergence` equality, embedded
    /// platform declarations, `ct_eq_32` digest match, and torsion-free Ed25519
    /// signature verification when signed.
    pub fn validate(&self, registry: &ProviderRegistry) -> Result<(), PreflightManifestError> {
        if self.schema_version != WORLD_PREFLIGHT_SCHEMA_VERSION {
            return Err(PreflightManifestError::UnsupportedVersion {
                field: "schema_version",
                found: self.schema_version,
                expected: WORLD_PREFLIGHT_SCHEMA_VERSION,
            });
        }
        if self.protocol_version != PREFLIGHT_PROTOCOL_VERSION {
            return Err(PreflightManifestError::UnsupportedVersion {
                field: "protocol_version",
                found: self.protocol_version,
                expected: PREFLIGHT_PROTOCOL_VERSION,
            });
        }
        validate_bounded_label(&self.world_id, "world_id", MAX_WORLD_ID_BYTES)?;
        validate_bounded_label(
            &self.release_digest,
            "release_digest",
            MAX_RELEASE_DIGEST_BYTES,
        )?;
        if self.portable_core != PORTABLE_CORE_SEMANTIC_V1 {
            return Err(PreflightManifestError::UnsupportedPortableCore(
                self.portable_core.clone(),
            ));
        }
        if self.supported_platforms.len() > MAX_PLATFORMS_PER_MANIFEST {
            return Err(PreflightManifestError::InvalidPlatformList(format!(
                "supported_platforms count {} exceeds {MAX_PLATFORMS_PER_MANIFEST}",
                self.supported_platforms.len()
            )));
        }
        for (idx, platform) in self.supported_platforms.iter().enumerate() {
            validate_bounded_label(platform, "supported_platforms[]", 64)?;
            if idx > 0 && self.supported_platforms[idx - 1] >= *platform {
                return Err(PreflightManifestError::InvalidPlatformList(
                    "supported_platforms must be strictly sorted and deduplicated".to_owned(),
                ));
            }
        }

        let req_doc = self
            .requirements
            .to_requirements_doc()
            .map_err(|err| PreflightManifestError::InvalidRequirements(err.to_string()))?;
        for cap in collect_referenced_caps(&req_doc.required) {
            validate_registered_cap(&cap, "requirements.required", registry)?;
        }
        for clause in &req_doc.optional {
            validate_bounded_label(&clause.id, "requirements.optional[].id", 128)?;
            if let Some(note) = &clause.degrade_note {
                validate_bounded_label(note, "requirements.optional[].degrade_note", 512)?;
            }
            for cap in collect_referenced_caps(&clause.expr) {
                validate_registered_cap(&cap, "requirements.optional", registry)?;
            }
        }
        for cap in self.host_ceiling.caps.keys() {
            validate_registered_cap(cap, "host_ceiling", registry)?;
        }

        let expected_divergence = compute_highest_divergence(self.specializations.as_ref());
        if self.highest_divergence != expected_divergence {
            return Err(PreflightManifestError::HighestDivergenceMismatch {
                claimed: self.highest_divergence,
                expected: expected_divergence,
            });
        }
        if let Some(spec) = &self.specializations {
            for entry in &spec.entries {
                validate_bounded_label(&entry.id, "specializations.entries[].id", 128)?;
                validate_bounded_label(&entry.platform, "specializations.entries[].platform", 64)?;
                validate_bounded_label(&entry.summary, "specializations.entries[].summary", 512)?;
                validate_bounded_label(
                    &entry.other_platform_behavior,
                    "specializations.entries[].other_platform_behavior",
                    512,
                )?;
            }
            let supported_set: Option<BTreeSet<String>> = (!self.supported_platforms.is_empty())
                .then(|| self.supported_platforms.iter().cloned().collect());
            validate_specializations(spec, supported_set.as_ref(), registry)
                .map_err(|err| PreflightManifestError::InvalidSpecializations(err.to_string()))?;
            if spec
                .entries
                .windows(2)
                .any(|w| (&w[0].id, &w[0].platform) >= (&w[1].id, &w[1].platform))
            {
                return Err(PreflightManifestError::InvalidSpecializations(
                    "specializations.entries must be canonically sorted by (id, platform)"
                        .to_owned(),
                ));
            }
            for entry in &spec.entries {
                if entry.requires_capabilities.windows(2).any(|w| w[0] > w[1]) {
                    return Err(PreflightManifestError::InvalidSpecializations(format!(
                        "specializations.entries[{}].requires_capabilities must be canonically sorted",
                        entry.id
                    )));
                }
            }
        }

        if self.platform_declarations.len() > MAX_PLATFORMS_PER_MANIFEST {
            return Err(PreflightManifestError::InvalidPlatformList(format!(
                "platform_declarations count {} exceeds {MAX_PLATFORMS_PER_MANIFEST}",
                self.platform_declarations.len()
            )));
        }
        for wire in &self.platform_declarations {
            let decl = wire.to_declaration()?;
            validate_bounded_label(&decl.platform, "platform_declarations[].platform", 64)?;
            validate_platform_declaration(&decl, None).map_err(|err| {
                PreflightManifestError::InvalidPlatformDeclaration(format!("{err:?}"))
            })?;
        }

        if let Some(scope) = &self.storage_scope {
            validate_bounded_label(&scope.disclosure, "storage_scope.disclosure", 512)?;
        }

        let expected_req_caps: Vec<String> = collect_referenced_caps(&req_doc.required)
            .into_iter()
            .collect();
        let expected_opt_ids: Vec<String> = req_doc.optional.iter().map(|c| c.id.clone()).collect();
        if self.summary.required_caps != expected_req_caps
            || self.summary.optional_clause_ids != expected_opt_ids
            || self.summary.default_purity_level != self.purity_level
            || self.summary.storage_scope != self.storage_scope
        {
            return Err(PreflightManifestError::InvalidField {
                field: "summary",
                detail: "summary disagrees with manifest body fields".to_owned(),
            });
        }

        self.verify_digest()?;
        if self.signature.is_some() {
            self.verify_signature()?;
        }
        Ok(())
    }

    /// Encode the full manifest envelope (body + `manifest_digest` + optional
    /// `signature`) as canonical CBOR (`<= MAX_PREFLIGHT_MANIFEST_BYTES`).
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, PreflightManifestError> {
        let req_doc = self
            .requirements
            .to_requirements_doc()
            .map_err(|err| PreflightManifestError::InvalidRequirements(err.to_string()))?;
        let mut entries = match self.body_to_cbor_value(&req_doc) {
            CborValue::Map(entries) => entries,
            _ => Vec::new(),
        };
        entries.push((
            CborValue::Text("manifest_digest".to_owned()),
            CborValue::Text(self.manifest_digest.clone()),
        ));
        entries.push((
            CborValue::Text("signature".to_owned()),
            match &self.signature {
                Some(sig) => CborValue::Map(vec![
                    (
                        CborValue::Text("signer_pk_hex".to_owned()),
                        CborValue::Text(sig.signer_pk_hex.clone()),
                    ),
                    (
                        CborValue::Text("signature_hex".to_owned()),
                        CborValue::Text(sig.signature_hex.clone()),
                    ),
                ]),
                None => CborValue::Null,
            },
        ));
        let bytes = encode_canonical(&CborValue::Map(entries))
            .map_err(|err| PreflightManifestError::Cbor(err.to_string()))?;
        if bytes.len() > MAX_PREFLIGHT_MANIFEST_BYTES {
            return Err(PreflightManifestError::PayloadTooLarge {
                bytes: bytes.len(),
                max: MAX_PREFLIGHT_MANIFEST_BYTES,
            });
        }
        Ok(bytes)
    }

    /// Decode a canonical CBOR manifest and run full fail-closed validation.
    pub fn from_canonical_cbor(
        bytes: &[u8],
        registry: &ProviderRegistry,
    ) -> Result<Self, PreflightManifestError> {
        if bytes.len() > MAX_PREFLIGHT_MANIFEST_BYTES {
            return Err(PreflightManifestError::PayloadTooLarge {
                bytes: bytes.len(),
                max: MAX_PREFLIGHT_MANIFEST_BYTES,
            });
        }
        let val =
            decode_canonical(bytes).map_err(|err| PreflightManifestError::Cbor(err.to_string()))?;
        let map = cbor_to_map(&val, "manifest")?;
        ensure_allowed_keys(
            &map,
            &[
                "schema_version",
                "protocol_version",
                "world_id",
                "release_digest",
                "portable_core",
                "purity_level",
                "supported_platforms",
                "highest_divergence",
                "requirements",
                "host_ceiling",
                "specializations",
                "platform_declarations",
                "storage_scope",
                "summary",
                "manifest_digest",
                "signature",
            ],
            "manifest",
        )?;

        let purity_raw = cbor_to_text(req_key(&map, "purity_level")?, "purity_level")?;
        let purity_level = PurityLevel::from_wire_name(purity_raw).ok_or_else(|| {
            PreflightManifestError::InvalidField {
                field: "purity_level",
                detail: format!("unknown purity level `{purity_raw}`"),
            }
        })?;
        let highest_divergence = parse_divergence_severity(cbor_to_text(
            req_key(&map, "highest_divergence")?,
            "highest_divergence",
        )?)?;
        let req_doc = requirements_from_cbor(req_key(&map, "requirements")?)?;
        let host_ceiling = offer_set_from_cbor(req_key(&map, "host_ceiling")?, "host_ceiling")?;
        let specializations = match req_key(&map, "specializations")? {
            CborValue::Null => None,
            other => Some(specializations_from_cbor(other)?),
        };
        let CborValue::Array(raw_decls) = req_key(&map, "platform_declarations")? else {
            return Err(PreflightManifestError::InvalidField {
                field: "platform_declarations",
                detail: "expected CBOR array".to_owned(),
            });
        };
        let mut platform_declarations = Vec::with_capacity(raw_decls.len());
        for raw_decl in raw_decls {
            platform_declarations.push(platform_decl_from_cbor(raw_decl)?);
        }
        let storage_scope = match req_key(&map, "storage_scope")? {
            CborValue::Null => None,
            other => Some(storage_scope_from_cbor(other)?),
        };
        let summary = summary_from_cbor(req_key(&map, "summary")?)?;
        let signature = match req_key(&map, "signature")? {
            CborValue::Null => None,
            other => {
                let smap = cbor_to_map(other, "signature")?;
                ensure_allowed_keys(&smap, &["signer_pk_hex", "signature_hex"], "signature")?;
                Some(ManifestSignature {
                    signer_pk_hex: cbor_to_text(
                        req_key(&smap, "signer_pk_hex")?,
                        "signature.signer_pk_hex",
                    )?
                    .to_owned(),
                    signature_hex: cbor_to_text(
                        req_key(&smap, "signature_hex")?,
                        "signature.signature_hex",
                    )?
                    .to_owned(),
                })
            }
        };

        let manifest = Self {
            schema_version: cbor_to_u32(req_key(&map, "schema_version")?, "schema_version")?,
            protocol_version: cbor_to_u32(req_key(&map, "protocol_version")?, "protocol_version")?,
            world_id: cbor_to_text(req_key(&map, "world_id")?, "world_id")?.to_owned(),
            release_digest: cbor_to_text(req_key(&map, "release_digest")?, "release_digest")?
                .to_owned(),
            portable_core: cbor_to_text(req_key(&map, "portable_core")?, "portable_core")?
                .to_owned(),
            purity_level,
            supported_platforms: strings_from_cbor(
                req_key(&map, "supported_platforms")?,
                "supported_platforms",
            )?,
            highest_divergence,
            requirements: CapRequirementsToml::from_requirements_doc(&req_doc),
            host_ceiling,
            specializations,
            platform_declarations,
            storage_scope,
            summary,
            manifest_digest: cbor_to_text(req_key(&map, "manifest_digest")?, "manifest_digest")?
                .to_owned(),
            signature,
        };
        manifest.validate(registry)?;
        Ok(manifest)
    }

    /// Serialize to deterministic sorted-key canonical JSON string (shared by
    /// HTTP, Gemini, CLI, and `/id-world/1` without extra crate dependencies).
    pub fn to_canonical_json(&self) -> Result<String, PreflightManifestError> {
        let value = serde_json::to_value(self)
            .map_err(|err| PreflightManifestError::Json(err.to_string()))?;
        let mut out = String::new();
        write_canonical_json(&value, &mut out)?;
        if out.len() > MAX_PREFLIGHT_MANIFEST_BYTES {
            return Err(PreflightManifestError::PayloadTooLarge {
                bytes: out.len(),
                max: MAX_PREFLIGHT_MANIFEST_BYTES,
            });
        }
        Ok(out)
    }

    /// Parse strict canonical JSON (rejecting duplicate keys and unknown
    /// fields) and run full fail-closed validation against `registry`.
    pub fn from_canonical_json(
        raw: &str,
        registry: &ProviderRegistry,
    ) -> Result<Self, PreflightManifestError> {
        if raw.len() > MAX_PREFLIGHT_MANIFEST_BYTES {
            return Err(PreflightManifestError::PayloadTooLarge {
                bytes: raw.len(),
                max: MAX_PREFLIGHT_MANIFEST_BYTES,
            });
        }
        let value = parse_json_without_duplicate_keys(raw)
            .map_err(|err| PreflightManifestError::Json(err.to_string()))?;
        let manifest: Self = serde_json::from_value(value)
            .map_err(|err| PreflightManifestError::Json(err.to_string()))?;
        manifest.validate(registry)?;
        Ok(manifest)
    }

    /// RFC 9110 strong quoted `ETag` header value (`"<64-hex>"`).
    #[must_use]
    pub fn etag(&self) -> String {
        format!("\"{}\"", self.manifest_digest)
    }

    /// RFC 9110 §13.1.2 `If-None-Match` weak comparison against [`Self::etag`].
    ///
    /// Accepts `*`, exact strong quoted tag `"<64-hex>"`, weak quoted tag
    /// `W/"<64-hex>"`, and comma-separated tag lists; rejects unquoted hex,
    /// lowercase `w/`, wrong length, or mismatched digests.
    #[must_use]
    pub fn matches_if_none_match(&self, header: &str) -> bool {
        let trimmed = header.trim();
        if trimmed == "*" {
            return true;
        }
        let Ok(expected) = self.manifest_digest_bytes() else {
            return false;
        };
        for candidate in split_etag_list(trimmed) {
            let tag = candidate.trim();
            let quoted = tag.strip_prefix("W/").unwrap_or(tag);
            let Some(inner) = quoted
                .strip_prefix('"')
                .and_then(|rest| rest.strip_suffix('"'))
            else {
                continue;
            };
            if let Ok(parsed) = hex_decode_32(inner, "if_none_match")
                && ct_eq_32(&parsed, &expected)
            {
                return true;
            }
        }
        false
    }

    /// Render a deterministic Track D §2.5 Pre-Connect Parity Card for
    /// `client_platform` and `offered_caps`.
    #[must_use]
    pub fn render_parity_card(
        &self,
        client_platform: &str,
        offered_caps: &BTreeSet<String>,
    ) -> String {
        let digest_prefix: String = self.manifest_digest.chars().take(16).collect();
        if let Some(spec) = &self.specializations {
            let eval = evaluate_specializations_with_aliases(spec, client_platform, offered_caps);
            let mut card = eval.render_parity_card(&self.world_id);
            let _ = writeln!(
                card,
                "  purity: {} | core: {} | digest: {digest_prefix}",
                self.purity_level.wire_name(),
                self.portable_core,
            );
            return card;
        }
        let mut out = String::new();
        let _ = writeln!(
            out,
            "[{client_platform}] world {} — {}",
            self.world_id,
            self.highest_divergence.wire_name()
        );
        let _ = writeln!(
            out,
            "  portable core: {} (identical rules across supported platforms)",
            self.portable_core
        );
        let _ = writeln!(
            out,
            "  purity: {} | digest: {digest_prefix}",
            self.purity_level.wire_name(),
        );
        if let Some(scope) = &self.storage_scope {
            let _ = writeln!(out, "  storage: {}", scope.disclosure);
        }
        out
    }
}

pub(crate) fn validate_registered_cap(
    cap: &str,
    context: &'static str,
    registry: &ProviderRegistry,
) -> Result<(), PreflightManifestError> {
    if cap == "*" || cap == UNKNOWN_CAP_USAGE_KEY || cap == TEST_PROBE_NAME {
        return Err(PreflightManifestError::DisallowedCapability {
            context,
            capability: cap.to_owned(),
        });
    }
    if registry.get(cap).is_none() {
        return Err(PreflightManifestError::DisallowedCapability {
            context,
            capability: cap.to_owned(),
        });
    }
    Ok(())
}

fn canonicalize_specializations(spec: &mut SpecializationManifest) {
    spec.entries
        .sort_by(|a, b| (&a.id, &a.platform).cmp(&(&b.id, &b.platform)));
    for entry in &mut spec.entries {
        entry.requires_capabilities.sort();
    }
}

pub(crate) fn compute_highest_divergence(
    specializations: Option<&SpecializationManifest>,
) -> DivergenceSeverity {
    specializations
        .and_then(|spec| spec.entries.iter().map(|e| e.divergence).max())
        .unwrap_or(DivergenceSeverity::CosmeticOnly)
}

fn storage_scope_to_cbor(scope: &StorageScopePolicy) -> CborValue {
    CborValue::Map(vec![
        (
            CborValue::Text("scope".to_owned()),
            CborValue::Text(scope.scope.wire_name().to_owned()),
        ),
        (
            CborValue::Text("mode".to_owned()),
            CborValue::Text(scope.mode.wire_name().to_owned()),
        ),
        (
            CborValue::Text("max_bytes".to_owned()),
            match scope.max_bytes {
                Some(n) => CborValue::UInt(n),
                None => CborValue::Null,
            },
        ),
        (
            CborValue::Text("max_files".to_owned()),
            match scope.max_files {
                Some(n) => CborValue::UInt(n),
                None => CborValue::Null,
            },
        ),
        (
            CborValue::Text("disclosure".to_owned()),
            CborValue::Text(scope.disclosure.clone()),
        ),
    ])
}

fn storage_scope_from_cbor(val: &CborValue) -> Result<StorageScopePolicy, PreflightManifestError> {
    let map = cbor_to_map(val, "storage_scope")?;
    ensure_allowed_keys(
        &map,
        &["scope", "mode", "max_bytes", "max_files", "disclosure"],
        "storage_scope",
    )?;
    let scope_raw = cbor_to_text(req_key(&map, "scope")?, "storage_scope.scope")?;
    let scope = StorageScopeKind::from_wire_name(scope_raw).ok_or_else(|| {
        PreflightManifestError::InvalidField {
            field: "storage_scope.scope",
            detail: format!("unknown storage scope `{scope_raw}`"),
        }
    })?;
    let mode_raw = cbor_to_text(req_key(&map, "mode")?, "storage_scope.mode")?;
    let mode = StorageAccessMode::from_wire_name(mode_raw).ok_or_else(|| {
        PreflightManifestError::InvalidField {
            field: "storage_scope.mode",
            detail: format!("unknown storage mode `{mode_raw}`"),
        }
    })?;
    let max_bytes = match req_key(&map, "max_bytes")? {
        CborValue::Null => None,
        other => Some(cbor_to_u64(other, "storage_scope.max_bytes")?),
    };
    let max_files = match req_key(&map, "max_files")? {
        CborValue::Null => None,
        other => Some(cbor_to_u64(other, "storage_scope.max_files")?),
    };
    let disclosure =
        cbor_to_text(req_key(&map, "disclosure")?, "storage_scope.disclosure")?.to_owned();
    Ok(StorageScopePolicy {
        scope,
        mode,
        max_bytes,
        max_files,
        disclosure,
    })
}

fn summary_to_cbor(summary: &SessionAgreementSummary) -> CborValue {
    CborValue::Map(vec![
        (
            CborValue::Text("required_caps".to_owned()),
            strings_to_cbor(&summary.required_caps),
        ),
        (
            CborValue::Text("optional_clause_ids".to_owned()),
            strings_to_cbor(&summary.optional_clause_ids),
        ),
        (
            CborValue::Text("default_purity_level".to_owned()),
            CborValue::Text(summary.default_purity_level.wire_name().to_owned()),
        ),
        (
            CborValue::Text("storage_scope".to_owned()),
            match &summary.storage_scope {
                Some(scope) => storage_scope_to_cbor(scope),
                None => CborValue::Null,
            },
        ),
    ])
}

fn summary_from_cbor(val: &CborValue) -> Result<SessionAgreementSummary, PreflightManifestError> {
    let map = cbor_to_map(val, "summary")?;
    ensure_allowed_keys(
        &map,
        &[
            "required_caps",
            "optional_clause_ids",
            "default_purity_level",
            "storage_scope",
        ],
        "summary",
    )?;
    let purity_raw = cbor_to_text(
        req_key(&map, "default_purity_level")?,
        "summary.default_purity_level",
    )?;
    let default_purity_level = PurityLevel::from_wire_name(purity_raw).ok_or_else(|| {
        PreflightManifestError::InvalidField {
            field: "summary.default_purity_level",
            detail: format!("unknown purity level `{purity_raw}`"),
        }
    })?;
    let storage_scope = match req_key(&map, "storage_scope")? {
        CborValue::Null => None,
        other => Some(storage_scope_from_cbor(other)?),
    };
    Ok(SessionAgreementSummary {
        required_caps: strings_from_cbor(req_key(&map, "required_caps")?, "summary.required_caps")?,
        optional_clause_ids: strings_from_cbor(
            req_key(&map, "optional_clause_ids")?,
            "summary.optional_clause_ids",
        )?,
        default_purity_level,
        storage_scope,
    })
}

fn split_etag_list(raw: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut in_quotes = false;
    for (idx, ch) in raw.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => {
                parts.push(&raw[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    parts.push(&raw[start..]);
    parts
}

fn write_canonical_json(value: &JsonValue, out: &mut String) -> Result<(), PreflightManifestError> {
    match value {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        JsonValue::Number(n) => {
            let encoded = serde_json::to_string(n)
                .map_err(|err| PreflightManifestError::Json(err.to_string()))?;
            out.push_str(&encoded);
        }
        JsonValue::String(s) => {
            let encoded = serde_json::to_string(s)
                .map_err(|err| PreflightManifestError::Json(err.to_string()))?;
            out.push_str(&encoded);
        }
        JsonValue::Array(items) => {
            out.push('[');
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                write_canonical_json(item, out)?;
            }
            out.push(']');
        }
        JsonValue::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (idx, key) in keys.into_iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                let encoded_key = serde_json::to_string(key)
                    .map_err(|err| PreflightManifestError::Json(err.to_string()))?;
                out.push_str(&encoded_key);
                out.push(':');
                if let Some(val) = map.get(key) {
                    write_canonical_json(val, out)?;
                }
            }
            out.push('}');
        }
    }
    Ok(())
}
