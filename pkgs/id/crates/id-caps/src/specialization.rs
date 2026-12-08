//! Platform specialization declarations and client pre-flight parity checks
//! (`IDEA-0447` / `IDEA-0533`).
//!
//! An app built on the portable `semantic/1` core may declare optional
//! platform-specific specializations (e.g. `local-fs-access` on `roc-world`,
//! `kitty-graphics` on terminals, `http-sse-stream` on HTTP) while staying
//! honest with every other client platform about what diverges and whether core
//! game/app rules remain identical.
//!
//! This module implements the Track D §2.3 TOML schema (used directly by
//! `pkgs/id/examples/tutorials/notes-wall/specializations.toml`), strict
//! validation against [`ProviderRegistry`] and optional supported platform
//! sets, contradiction gating for `default_equivalence = "identical-rules"`,
//! deterministic canonical SHA-256 digests, and client pre-flight parity cards.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::cap_expr::ParamVal;
use crate::world_caps::{ProviderRegistry, UNKNOWN_CAP_USAGE_KEY};

/// Current specialization manifest schema version.
pub const SPECIALIZATION_SCHEMA_VERSION: u32 = 1;

/// Portable core contract identifier supported by v1 manifests.
pub const PORTABLE_CORE_SEMANTIC_V1: &str = "semantic/1";

/// Domain-separation prefix hashed into [`SpecializationManifest::canonical_bytes`].
const SPECIALIZATION_MANIFEST_DOMAIN: &[u8] = b"id.specializations.v1";

/// Name of the test-only registry probe provider that must always fail closed.
const TEST_PROBE_NAME: &str = "RegistryProbe";

/// Whether specialized behavior preserves identical core rules across platforms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EquivalenceMode {
    /// Core rules and outcomes are identical on every supported platform.
    IdenticalRules,
    /// Platform specialization may alter rules or outcomes across platforms.
    PlatformDivergent,
}

impl EquivalenceMode {
    /// Stable kebab-case wire name.
    #[must_use]
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::IdenticalRules => "identical-rules",
            Self::PlatformDivergent => "platform-divergent",
        }
    }
}

/// Closed taxonomy of platform specialization kinds (Track D §2.2–2.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SpecializationKind {
    /// Raw HTML markup specialization.
    RawHtml,
    /// Raw CSS styling specialization.
    RawCss,
    /// Raw HTTP header control.
    RawHttpHeaders,
    /// HTTP cookie handling.
    HttpCookies,
    /// HTTP Server-Sent Events streaming.
    HttpSseStream,
    /// Kitty graphics protocol image rendering.
    KittyGraphics,
    /// Kitty enhanced keyboard protocol.
    KittyKeyboard,
    /// Platform-specific terminal keybindings.
    TerminalKeybindings,
    /// Gemini client certificate identity hook.
    GeminiClientCert,
    /// Scoped local filesystem access.
    LocalFsAccess,
    /// Native engine rendering/audio hook.
    NativeEngineHook,
}

impl SpecializationKind {
    /// Stable kebab-case wire name.
    #[must_use]
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::RawHtml => "raw-html",
            Self::RawCss => "raw-css",
            Self::RawHttpHeaders => "raw-http-headers",
            Self::HttpCookies => "http-cookies",
            Self::HttpSseStream => "http-sse-stream",
            Self::KittyGraphics => "kitty-graphics",
            Self::KittyKeyboard => "kitty-keyboard",
            Self::TerminalKeybindings => "terminal-keybindings",
            Self::GeminiClientCert => "gemini-client-cert",
            Self::LocalFsAccess => "local-fs-access",
            Self::NativeEngineHook => "native-engine-hook",
        }
    }
}

/// Ordered divergence severity of a platform specialization.
///
/// Ordering: `CosmeticOnly < ErgonomicEnhanced < FeatureExtended < RulesDivergent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DivergenceSeverity {
    /// Pure visual/styling differences; zero ergonomic or functional change.
    CosmeticOnly,
    /// Enhanced input/rendering ergonomics without new domain capabilities.
    ErgonomicEnhanced,
    /// Extra platform-local feature that does not change shared core rules.
    FeatureExtended,
    /// Alters shared core rules or outcomes across platforms (blocking interstitial).
    RulesDivergent,
}

impl DivergenceSeverity {
    /// 0-based severity ordinal (`0..=3`).
    #[must_use]
    pub const fn ordinal(self) -> u8 {
        match self {
            Self::CosmeticOnly => 0,
            Self::ErgonomicEnhanced => 1,
            Self::FeatureExtended => 2,
            Self::RulesDivergent => 3,
        }
    }

    /// Stable kebab-case wire name.
    #[must_use]
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::CosmeticOnly => "cosmetic-only",
            Self::ErgonomicEnhanced => "ergonomic-enhanced",
            Self::FeatureExtended => "feature-extended",
            Self::RulesDivergent => "rules-divergent",
        }
    }

    /// True iff clients must show a blocking interstitial before joining.
    #[must_use]
    pub const fn requires_blocking_interstitial(self) -> bool {
        matches!(self, Self::RulesDivergent)
    }
}

/// One declared platform specialization entry (`[[specializations.entries]]`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpecializationEntry {
    /// Unique identifier within the manifest.
    pub id: String,
    /// Target platform name (e.g. `"roc-world"`, `"roc-web-wasm"`).
    pub platform: String,
    /// Closed specialization kind.
    pub kind: SpecializationKind,
    /// Ordered divergence severity.
    pub divergence: DivergenceSeverity,
    /// Human-readable summary shown to users on the target platform.
    pub summary: String,
    /// Whether this specialization affects the observable behavior of users on
    /// other platforms.
    pub affects_other_platforms: bool,
    /// Honest description of what users on other platforms experience instead.
    pub other_platform_behavior: String,
    /// Capability names required when this specialization is active.
    pub requires_capabilities: Vec<String>,
    /// Optional structured parameters describing specialization tuning.
    #[serde(default)]
    pub params: BTreeMap<String, ParamVal>,
}

/// Complete specialization declaration manifest (`[specializations]`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpecializationManifest {
    /// Schema version; must equal [`SPECIALIZATION_SCHEMA_VERSION`].
    pub schema_version: u32,
    /// Portable core identifier; v1 requires [`PORTABLE_CORE_SEMANTIC_V1`].
    pub portable_core: String,
    /// Default cross-platform equivalence claim.
    pub default_equivalence: EquivalenceMode,
    /// Non-empty list of specialization entries.
    pub entries: Vec<SpecializationEntry>,
}

impl SpecializationManifest {
    /// Deterministic, domain-separated canonical byte encoding for content
    /// addressing and signature coverage.
    #[must_use]
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        write_bytes(&mut buf, SPECIALIZATION_MANIFEST_DOMAIN);
        buf.extend_from_slice(&self.schema_version.to_be_bytes());
        write_str(&mut buf, &self.portable_core);
        write_str(&mut buf, self.default_equivalence.wire_name());
        write_len(&mut buf, self.entries.len());
        for entry in &self.entries {
            write_str(&mut buf, &entry.id);
            write_str(&mut buf, &entry.platform);
            write_str(&mut buf, entry.kind.wire_name());
            write_str(&mut buf, entry.divergence.wire_name());
            write_str(&mut buf, &entry.summary);
            buf.push(u8::from(entry.affects_other_platforms));
            write_str(&mut buf, &entry.other_platform_behavior);
            write_len(&mut buf, entry.requires_capabilities.len());
            for cap in &entry.requires_capabilities {
                write_str(&mut buf, cap);
            }
            write_params(&mut buf, &entry.params);
        }
        buf
    }

    /// SHA-256 content digest over [`Self::canonical_bytes`].
    #[must_use]
    pub fn digest(&self) -> [u8; 32] {
        let mut hasher = Sha256::new();
        hasher.update(self.canonical_bytes());
        let finalized = hasher.finalize();
        let mut out = [0u8; 32];
        out.copy_from_slice(&finalized);
        out
    }

    /// Lowercase hexadecimal encoding of [`Self::digest`].
    #[must_use]
    pub fn digest_hex(&self) -> String {
        to_hex(&self.digest())
    }
}

/// Error returned while parsing or validating a [`SpecializationManifest`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpecializationError {
    /// Underlying TOML syntax or schema mismatch error.
    TomlParse(String),
    /// Unsupported `schema_version`.
    UnsupportedSchemaVersion(u32),
    /// Unsupported `portable_core` value.
    UnsupportedPortableCore(String),
    /// Manifest declared zero entries.
    EmptyEntries,
    /// A required string field was empty or whitespace-only.
    EmptyField {
        /// Entry id (empty if top-level).
        entry_id: String,
        /// Field name.
        field: &'static str,
    },
    /// Duplicate `entries[].id`.
    DuplicateEntryId(String),
    /// Entry names a platform absent from `supported_platforms`.
    UnsupportedPlatform {
        /// Entry id.
        entry_id: String,
        /// Platform name.
        platform: String,
    },
    /// Entry requires a capability absent from the registry (or wildcard/probe).
    UnknownCapability {
        /// Entry id.
        entry_id: String,
        /// Capability name.
        capability: String,
    },
    /// Entry contradicts `default_equivalence = "identical-rules"`.
    EquivalenceContradiction {
        /// Entry id.
        entry_id: String,
        /// Reason for the contradiction.
        reason: String,
    },
}

impl fmt::Display for SpecializationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TomlParse(msg) => write!(f, "failed to parse specializations TOML: {msg}"),
            Self::UnsupportedSchemaVersion(v) => {
                write!(
                    f,
                    "unsupported specializations schema_version {v} (expected {SPECIALIZATION_SCHEMA_VERSION})"
                )
            }
            Self::UnsupportedPortableCore(core) => {
                write!(
                    f,
                    "unsupported portable_core `{core}` (expected `{PORTABLE_CORE_SEMANTIC_V1}`)"
                )
            }
            Self::EmptyEntries => {
                write!(f, "specializations manifest must declare at least one entry")
            }
            Self::EmptyField { entry_id, field } => {
                if entry_id.is_empty() {
                    write!(f, "required field `{field}` must not be empty")
                } else {
                    write!(f, "entry `{entry_id}`: field `{field}` must not be empty")
                }
            }
            Self::DuplicateEntryId(id) => write!(f, "duplicate specialization entry id `{id}`"),
            Self::UnsupportedPlatform { entry_id, platform } => {
                write!(
                    f,
                    "entry `{entry_id}` targets platform `{platform}` which is not in supported platforms"
                )
            }
            Self::UnknownCapability {
                entry_id,
                capability,
            } => {
                write!(
                    f,
                    "entry `{entry_id}` requires unknown or disallowed capability `{capability}`"
                )
            }
            Self::EquivalenceContradiction { entry_id, reason } => {
                write!(
                    f,
                    "entry `{entry_id}` contradicts default_equivalence = identical-rules: {reason}"
                )
            }
        }
    }
}

impl std::error::Error for SpecializationError {}

/// A specialization that activates on the evaluating client's platform.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ActiveSpecialization {
    /// Entry id.
    pub id: String,
    /// Specialization kind.
    pub kind: SpecializationKind,
    /// Divergence severity.
    pub divergence: DivergenceSeverity,
    /// Summary shown on this platform.
    pub summary: String,
    /// Required capabilities not currently offered by the client/host.
    pub missing_capabilities: BTreeSet<String>,
}

/// A specialization targeting a *different* platform, disclosed to the client
/// for parity transparency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OtherPlatformSpecialization {
    /// Entry id.
    pub id: String,
    /// Platform where this specialization runs.
    pub platform: String,
    /// Specialization kind.
    pub kind: SpecializationKind,
    /// Divergence severity.
    pub divergence: DivergenceSeverity,
    /// Honest behavior on the evaluating client's platform.
    pub other_platform_behavior: String,
    /// Whether this entry affects other platforms.
    pub affects_other_platforms: bool,
}

/// Deterministic pre-flight parity evaluation of a [`SpecializationManifest`]
/// for a specific client platform and offered capability set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SpecializationPreflight {
    /// Platform name evaluated.
    pub client_platform: String,
    /// Highest divergence severity declared across the manifest.
    pub highest_divergence: DivergenceSeverity,
    /// True iff `default_equivalence == IdenticalRules` and no entry is
    /// `RulesDivergent` or `affects_other_platforms`.
    pub identical_core_rules: bool,
    /// True iff any specialization has [`DivergenceSeverity::RulesDivergent`].
    pub requires_blocking_interstitial: bool,
    /// Specializations active on `client_platform`.
    pub active_here: Vec<ActiveSpecialization>,
    /// Specializations active only on other platforms.
    pub other_platforms: Vec<OtherPlatformSpecialization>,
    /// Union of missing capabilities across all `active_here` entries.
    pub missing_capabilities: BTreeSet<String>,
    /// SHA-256 digest of the evaluated manifest.
    pub manifest_digest: [u8; 32],
}

impl SpecializationPreflight {
    /// True iff no blocking interstitial is required and every active
    /// specialization's required capabilities are offered.
    #[must_use]
    pub fn passes(&self) -> bool {
        !self.requires_blocking_interstitial && self.missing_capabilities.is_empty()
    }

    /// Render a deterministic human-readable parity card matching the Track D
    /// pre-flight disclosure summary format.
    #[must_use]
    pub fn render_parity_card(&self, world_name: &str) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "[{}] world {} — {}",
            self.client_platform,
            world_name,
            self.highest_divergence.wire_name()
        );
        if self.requires_blocking_interstitial {
            let _ = writeln!(
                out,
                "  BLOCKING INTERSTITIAL: rules-divergent specialization declared"
            );
        }
        for active in &self.active_here {
            let _ = writeln!(
                out,
                "  active here: {} ({}): {}",
                active.id,
                active.kind.wire_name(),
                active.summary
            );
            if !active.missing_capabilities.is_empty() {
                let missing: Vec<&str> = active
                    .missing_capabilities
                    .iter()
                    .map(String::as_str)
                    .collect();
                let _ = writeln!(out, "    missing capabilities: {}", missing.join(", "));
            }
        }
        for other in &self.other_platforms {
            let _ = writeln!(
                out,
                "  only on {}: {}. Here: {}",
                other.platform, other.id, other.other_platform_behavior
            );
        }
        out
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSpecializationFile {
    specializations: SpecializationManifest,
}

/// Parse a `specializations.toml` document with a top-level `[specializations]`
/// table and `[[specializations.entries]]` array.
pub fn parse_specializations_toml(input: &str) -> Result<SpecializationManifest, SpecializationError> {
    let parsed: RawSpecializationFile =
        toml::from_str(input).map_err(|err| SpecializationError::TomlParse(err.to_string()))?;
    Ok(parsed.specializations)
}

/// Validate a [`SpecializationManifest`] against schema rules, optional
/// `supported_platforms`, and `registry`.
///
/// Fails closed if any `requires_capabilities` entry is missing from `registry`,
/// is `"*"` or `"<unknown>"`, or names the test probe `RegistryProbe`, or if an
/// entry contradicts `default_equivalence = "identical-rules"`.
pub fn validate_specializations(
    manifest: &SpecializationManifest,
    supported_platforms: Option<&BTreeSet<String>>,
    registry: &ProviderRegistry,
) -> Result<(), SpecializationError> {
    if manifest.schema_version != SPECIALIZATION_SCHEMA_VERSION {
        return Err(SpecializationError::UnsupportedSchemaVersion(
            manifest.schema_version,
        ));
    }
    if manifest.portable_core != PORTABLE_CORE_SEMANTIC_V1 {
        return Err(SpecializationError::UnsupportedPortableCore(
            manifest.portable_core.clone(),
        ));
    }
    if manifest.entries.is_empty() {
        return Err(SpecializationError::EmptyEntries);
    }

    let mut seen_ids = BTreeSet::new();
    for entry in &manifest.entries {
        if entry.id.trim().is_empty() {
            return Err(SpecializationError::EmptyField {
                entry_id: String::new(),
                field: "id",
            });
        }
        if !seen_ids.insert(entry.id.as_str()) {
            return Err(SpecializationError::DuplicateEntryId(entry.id.clone()));
        }
        if entry.platform.trim().is_empty() {
            return Err(SpecializationError::EmptyField {
                entry_id: entry.id.clone(),
                field: "platform",
            });
        }
        if entry.summary.trim().is_empty() {
            return Err(SpecializationError::EmptyField {
                entry_id: entry.id.clone(),
                field: "summary",
            });
        }
        if entry.other_platform_behavior.trim().is_empty() {
            return Err(SpecializationError::EmptyField {
                entry_id: entry.id.clone(),
                field: "other_platform_behavior",
            });
        }
        if let Some(supported) = supported_platforms
            && !supported.contains(&entry.platform)
        {
            return Err(SpecializationError::UnsupportedPlatform {
                entry_id: entry.id.clone(),
                platform: entry.platform.clone(),
            });
        }

        for cap in &entry.requires_capabilities {
            if cap == "*"
                || cap == UNKNOWN_CAP_USAGE_KEY
                || cap == TEST_PROBE_NAME
                || registry.get(cap).is_none()
            {
                return Err(SpecializationError::UnknownCapability {
                    entry_id: entry.id.clone(),
                    capability: cap.clone(),
                });
            }
        }

        if manifest.default_equivalence == EquivalenceMode::IdenticalRules {
            if entry.divergence == DivergenceSeverity::RulesDivergent {
                return Err(SpecializationError::EquivalenceContradiction {
                    entry_id: entry.id.clone(),
                    reason: "divergence cannot be `rules-divergent` under `identical-rules`"
                        .to_owned(),
                });
            }
            if entry.affects_other_platforms {
                return Err(SpecializationError::EquivalenceContradiction {
                    entry_id: entry.id.clone(),
                    reason: "`affects_other_platforms` cannot be true under `identical-rules`"
                        .to_owned(),
                });
            }
        }
    }

    Ok(())
}

/// Evaluate a [`SpecializationManifest`] for a client running on
/// `client_platform` with `offered_capabilities`.
#[must_use]
pub fn evaluate_specializations(
    manifest: &SpecializationManifest,
    client_platform: &str,
    offered_capabilities: &BTreeSet<String>,
) -> SpecializationPreflight {
    let mut active_here = Vec::new();
    let mut other_platforms = Vec::new();
    let mut missing_capabilities = BTreeSet::new();
    let mut highest_divergence = DivergenceSeverity::CosmeticOnly;
    let mut any_rules_divergent = false;
    let mut any_affects_other = false;

    for entry in &manifest.entries {
        if entry.divergence > highest_divergence {
            highest_divergence = entry.divergence;
        }
        if entry.divergence == DivergenceSeverity::RulesDivergent {
            any_rules_divergent = true;
        }
        if entry.affects_other_platforms {
            any_affects_other = true;
        }

        if entry.platform == client_platform {
            let entry_missing: BTreeSet<String> = entry
                .requires_capabilities
                .iter()
                .filter(|cap| !offered_capabilities.contains(*cap))
                .cloned()
                .collect();
            missing_capabilities.extend(entry_missing.iter().cloned());
            active_here.push(ActiveSpecialization {
                id: entry.id.clone(),
                kind: entry.kind,
                divergence: entry.divergence,
                summary: entry.summary.clone(),
                missing_capabilities: entry_missing,
            });
        } else {
            other_platforms.push(OtherPlatformSpecialization {
                id: entry.id.clone(),
                platform: entry.platform.clone(),
                kind: entry.kind,
                divergence: entry.divergence,
                other_platform_behavior: entry.other_platform_behavior.clone(),
                affects_other_platforms: entry.affects_other_platforms,
            });
        }
    }

    let identical_core_rules = manifest.default_equivalence == EquivalenceMode::IdenticalRules
        && !any_rules_divergent
        && !any_affects_other;

    SpecializationPreflight {
        client_platform: client_platform.to_owned(),
        highest_divergence,
        identical_core_rules,
        requires_blocking_interstitial: any_rules_divergent,
        active_here,
        other_platforms,
        missing_capabilities,
        manifest_digest: manifest.digest(),
    }
}

fn write_len(buf: &mut Vec<u8>, len: usize) {
    let len_u32 = u32::try_from(len).unwrap_or(u32::MAX);
    buf.extend_from_slice(&len_u32.to_be_bytes());
}

fn write_bytes(buf: &mut Vec<u8>, bytes: &[u8]) {
    write_len(buf, bytes.len());
    buf.extend_from_slice(bytes);
}

fn write_str(buf: &mut Vec<u8>, s: &str) {
    write_bytes(buf, s.as_bytes());
}

fn write_params(buf: &mut Vec<u8>, params: &BTreeMap<String, ParamVal>) {
    write_len(buf, params.len());
    for (k, v) in params {
        write_str(buf, k);
        match v {
            ParamVal::Str(s) => {
                buf.push(1);
                write_str(buf, s);
            }
            ParamVal::Int(i) => {
                buf.push(2);
                buf.extend_from_slice(&i.to_be_bytes());
            }
            ParamVal::Bool(b) => {
                buf.push(3);
                buf.push(u8::from(*b));
            }
            ParamVal::StrList(list) => {
                buf.push(4);
                write_len(buf, list.len());
                for item in list {
                    write_str(buf, item);
                }
            }
        }
    }
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::world_caps::PROVIDER_REGISTRY;

    const SAMPLE_TOML: &str = r#"
[specializations]
schema_version = 1
portable_core = "semantic/1"
default_equivalence = "identical-rules"

[[specializations.entries]]
id = "local-export-folder"
platform = "roc-world"
kind = "local-fs-access"
divergence = "feature-extended"
summary = "Writes exported notes into a dedicated local folder."
affects_other_platforms = false
other_platform_behavior = "Other platforms show notes inline."
requires_capabilities = ["fs.sandbox.write"]
params = { scope = "per-world", max_files = 16, atomic = true, formats = ["md", "txt"] }
"#;

    #[test]
    fn parse_validate_and_evaluate_sample_manifest() {
        let manifest = parse_specializations_toml(SAMPLE_TOML).unwrap();
        let supported: BTreeSet<String> = ["roc-world", "roc-web-wasm"]
            .into_iter()
            .map(ToOwned::to_owned)
            .collect();
        validate_specializations(&manifest, Some(&supported), &PROVIDER_REGISTRY).unwrap();

        let offered_with_fs = BTreeSet::from(["fs.sandbox.write".to_owned()]);
        let on_world = evaluate_specializations(&manifest, "roc-world", &offered_with_fs);
        assert!(on_world.passes());
        assert!(on_world.identical_core_rules);
        assert!(!on_world.requires_blocking_interstitial);
        assert_eq!(on_world.highest_divergence, DivergenceSeverity::FeatureExtended);
        assert_eq!(on_world.active_here.len(), 1);
        assert_eq!(on_world.other_platforms.len(), 0);

        let on_web = evaluate_specializations(&manifest, "roc-web-wasm", &BTreeSet::new());
        assert!(on_web.passes());
        assert_eq!(on_web.active_here.len(), 0);
        assert_eq!(on_web.other_platforms.len(), 1);
        assert_eq!(on_web.manifest_digest, on_world.manifest_digest);
        let card = on_web.render_parity_card("notes-wall");
        assert!(card.contains("[roc-web-wasm] world notes-wall — feature-extended"));
        assert!(card.contains("only on roc-world: local-export-folder"));
    }

    #[test]
    fn rejects_identical_rules_contradiction() {
        let bad = r#"
[specializations]
schema_version = 1
portable_core = "semantic/1"
default_equivalence = "identical-rules"

[[specializations.entries]]
id = "divergent-physics"
platform = "roc-world"
kind = "native-engine-hook"
divergence = "rules-divergent"
summary = "Different physics tick rate."
affects_other_platforms = false
other_platform_behavior = "Uses discrete grid."
requires_capabilities = []
"#;
        let manifest = parse_specializations_toml(bad).unwrap();
        assert!(matches!(
            validate_specializations(&manifest, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::EquivalenceContradiction { .. })
        ));
    }

    #[test]
    fn rules_divergent_requires_blocking_interstitial() {
        let divergent = r#"
[specializations]
schema_version = 1
portable_core = "semantic/1"
default_equivalence = "platform-divergent"

[[specializations.entries]]
id = "divergent-physics"
platform = "roc-world"
kind = "native-engine-hook"
divergence = "rules-divergent"
summary = "Different physics tick rate."
affects_other_platforms = true
other_platform_behavior = "Uses discrete grid."
requires_capabilities = []
"#;
        let manifest = parse_specializations_toml(divergent).unwrap();
        validate_specializations(&manifest, None, &PROVIDER_REGISTRY).unwrap();
        let preflight = evaluate_specializations(&manifest, "roc-web-wasm", &BTreeSet::new());
        assert!(preflight.requires_blocking_interstitial);
        assert!(!preflight.identical_core_rules);
        assert!(!preflight.passes());
    }

    #[test]
    fn rejects_unknown_or_probe_capability() {
        for bad_cap in ["*", "<unknown>", "RegistryProbe", "not.a.cap"] {
            let toml_str = format!(
                r#"
[specializations]
schema_version = 1
portable_core = "semantic/1"
default_equivalence = "identical-rules"

[[specializations.entries]]
id = "bad"
platform = "roc-world"
kind = "local-fs-access"
divergence = "feature-extended"
summary = "s"
affects_other_platforms = false
other_platform_behavior = "o"
requires_capabilities = ["{bad_cap}"]
"#
            );
            let manifest = parse_specializations_toml(&toml_str).unwrap();
            assert!(matches!(
                validate_specializations(&manifest, None, &PROVIDER_REGISTRY),
                Err(SpecializationError::UnknownCapability { .. })
            ));
        }
    }
}
