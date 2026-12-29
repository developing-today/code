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

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::cap_expr::ParamVal;
use crate::platform_declaration::PlatformDeclaration;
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
    /// Whether this mode asserts identical core rules across all platforms.
    #[must_use]
    pub const fn is_identical_rules(self) -> bool {
        matches!(self, Self::IdenticalRules)
    }

    /// Whether this mode allows platform-divergent core rules.
    #[must_use]
    pub const fn is_platform_divergent(self) -> bool {
        matches!(self, Self::PlatformDivergent)
    }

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

    /// Whether this divergence is purely cosmetic.
    #[must_use]
    pub const fn is_cosmetic(self) -> bool {
        matches!(self, Self::CosmeticOnly)
    }

    /// Whether this divergence alters shared core rules across platforms.
    #[must_use]
    pub const fn is_rules_divergent(self) -> bool {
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

impl SpecializationEntry {
    /// Whether activating this entry requires a blocking client interstitial.
    #[must_use]
    pub const fn requires_interstitial(&self) -> bool {
        self.divergence.requires_blocking_interstitial()
    }

    /// Whether this entry targets `platform` (exact canonical match).
    #[must_use]
    pub fn targets_platform(&self, platform: &str) -> bool {
        self.platform == platform
    }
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
    fn sorted_entries(&self) -> Vec<&SpecializationEntry> {
        let mut entries: Vec<_> = self.entries.iter().collect();
        entries.sort_by(|a, b| (&a.id, &a.platform).cmp(&(&b.id, &b.platform)));
        entries
    }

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
        for entry in self.sorted_entries() {
            write_str(&mut buf, &entry.id);
            write_str(&mut buf, &entry.platform);
            write_str(&mut buf, entry.kind.wire_name());
            write_str(&mut buf, entry.divergence.wire_name());
            write_str(&mut buf, &entry.summary);
            buf.push(u8::from(entry.affects_other_platforms));
            write_str(&mut buf, &entry.other_platform_behavior);
            let mut sorted_caps: Vec<&str> = entry
                .requires_capabilities
                .iter()
                .map(String::as_str)
                .collect();
            sorted_caps.sort_unstable();
            write_len(&mut buf, sorted_caps.len());
            for cap in sorted_caps {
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

    /// Total number of declared specialization entries.
    #[must_use]
    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    /// All specialization entries targeting `platform`, in manifest order.
    #[must_use]
    pub fn entries_for_platform(&self, platform: &str) -> Vec<&SpecializationEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.targets_platform(platform))
            .collect()
    }

    /// Highest [`DivergenceSeverity`] declared across all entries, if any.
    #[must_use]
    pub fn max_divergence(&self) -> Option<DivergenceSeverity> {
        self.entries.iter().map(|entry| entry.divergence).max()
    }

    /// Whether any entry in this manifest requires a blocking interstitial.
    #[must_use]
    pub fn has_blocking_divergence(&self) -> bool {
        self.entries
            .iter()
            .any(SpecializationEntry::requires_interstitial)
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
    /// An identifier field (`id`/`platform`) contains whitespace. Both are
    /// compared exactly during evaluation, so a padded value would silently
    /// reclassify the entry (e.g. a padded platform never activates here and
    /// its required capabilities stop blocking).
    NonCanonicalField {
        /// Entry id as declared.
        entry_id: String,
        /// Field name.
        field: &'static str,
    },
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
                write!(
                    f,
                    "specializations manifest must declare at least one entry"
                )
            }
            Self::EmptyField { entry_id, field } => {
                if entry_id.is_empty() {
                    write!(f, "required field `{field}` must not be empty")
                } else {
                    write!(f, "entry `{entry_id}`: field `{field}` must not be empty")
                }
            }
            Self::DuplicateEntryId(id) => write!(f, "duplicate specialization entry id `{id}`"),
            Self::NonCanonicalField { entry_id, field } => write!(
                f,
                "entry `{entry_id}`: field `{field}` must not contain whitespace"
            ),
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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
            parity_line_text(&self.client_platform),
            parity_line_text(world_name),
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
                parity_line_text(&active.id),
                active.kind.wire_name(),
                parity_line_text(&active.summary)
            );
            if !active.missing_capabilities.is_empty() {
                let missing: Vec<Cow<'_, str>> = active
                    .missing_capabilities
                    .iter()
                    .map(|name| parity_line_text(name))
                    .collect();
                let _ = writeln!(out, "    missing capabilities: {}", missing.join(", "));
            }
        }
        for other in &self.other_platforms {
            let _ = writeln!(
                out,
                "  only on {}: {}. Here: {}",
                parity_line_text(&other.platform),
                parity_line_text(&other.id),
                parity_line_text(&other.other_platform_behavior)
            );
        }
        out
    }
}

// User-visible fields are plain text, never new rows in the parity card.
fn parity_line_text(value: &str) -> Cow<'_, str> {
    fn separator(character: char) -> bool {
        character.is_control() || matches!(character, '\u{2028}' | '\u{2029}')
    }
    fn directional_format(character: char) -> bool {
        matches!(
            character,
            '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
    }
    if value.chars().any(|c| separator(c) || directional_format(c)) {
        Cow::Owned(
            value
                .chars()
                .filter(|&c| !directional_format(c))
                .map(|c| if separator(c) { ' ' } else { c })
                .collect(),
        )
    } else {
        Cow::Borrowed(value)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSpecializationFile {
    specializations: SpecializationManifest,
}

/// Parse a `specializations.toml` document with a top-level `[specializations]`
/// table and `[[specializations.entries]]` array.
pub fn parse_specializations_toml(
    input: &str,
) -> Result<SpecializationManifest, SpecializationError> {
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
        if entry.id.chars().any(char::is_whitespace) {
            return Err(SpecializationError::NonCanonicalField {
                entry_id: entry.id.clone(),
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
        if entry.platform.chars().any(char::is_whitespace) {
            return Err(SpecializationError::NonCanonicalField {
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

    // Display the same canonical manifest in the same order on every client.
    for entry in manifest.sorted_entries() {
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

// ---------------------------------------------------------------------------
// IDEA-0652: Epoch-to-Epoch Specialization Parity-Drift Detector
// ---------------------------------------------------------------------------

/// Recorded specialization parity snapshot for one platform at one
/// [`PlatformDeclaration`] epoch (`IDEA-0652`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlatformParitySnapshot {
    /// Platform identifier evaluated.
    pub platform: String,
    /// Forward-only epoch from [`PlatformDeclaration::epoch`].
    pub declaration_epoch: u64,
    /// 64-char hex digest from [`PlatformDeclaration::digest`].
    pub declaration_digest: String,
    /// SHA-256 digest of the pinned [`SpecializationManifest`].
    pub manifest_digest: [u8; 32],
    /// Evaluated parity card for `platform` at `declaration_epoch`.
    pub preflight: SpecializationPreflight,
}

impl PlatformParitySnapshot {
    /// Capture a deterministic [`PlatformParitySnapshot`] by evaluating
    /// `manifest` against `declaration`.
    #[must_use]
    pub fn capture(manifest: &SpecializationManifest, declaration: &PlatformDeclaration) -> Self {
        let offered: BTreeSet<String> = declaration.offered_capabilities.iter().cloned().collect();
        let preflight = evaluate_specializations(manifest, &declaration.platform, &offered);
        Self {
            platform: declaration.platform.clone(),
            declaration_epoch: declaration.epoch,
            declaration_digest: declaration.digest(),
            manifest_digest: manifest.digest(),
            preflight,
        }
    }
}

/// Ordered severity of specialization parity drift (`IDEA-0652`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParityDriftSeverity {
    /// Zero parity drift detected.
    None,
    /// Informational / non-regressive drift (e.g. capability restored,
    /// divergence reduced, or harmless manifest update).
    Informational,
    /// Actionable parity regression warning (e.g. active specialization lost a
    /// required capability, specialization removed, or `other_platform_behavior`
    /// changed).
    Warning,
    /// Blocking parity failure (platform mismatch, epoch regression, same-epoch
    /// declaration equivocation, `rules-divergent` escalation, loss of identical
    /// core rules, or newly introduced blocking interstitial).
    Blocking,
}

/// Individual parity-drift finding between two [`PlatformParitySnapshot`]s
/// (`IDEA-0652`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ParityDriftFinding {
    /// Snapshots belong to different platforms (fail-closed blocking).
    PlatformMismatch {
        /// Baseline platform identifier.
        baseline_platform: String,
        /// Candidate platform identifier.
        candidate_platform: String,
    },
    /// Candidate declaration epoch moved backward (violates D4 monotonicity).
    EpochRegression {
        /// Baseline epoch.
        baseline_epoch: u64,
        /// Candidate epoch (`< baseline_epoch`).
        candidate_epoch: u64,
    },
    /// Same declaration epoch carried two different [`PlatformDeclaration`] digests.
    SameEpochDeclarationEquivocation {
        /// Epoch shared by both snapshots.
        epoch: u64,
        /// Baseline declaration digest.
        baseline_digest: String,
        /// Candidate declaration digest.
        candidate_digest: String,
    },
    /// The pinned [`SpecializationManifest`] digest changed between snapshots.
    ManifestDigestChanged {
        /// Baseline manifest SHA-256 digest.
        baseline_digest: [u8; 32],
        /// Candidate manifest SHA-256 digest.
        candidate_digest: [u8; 32],
    },
    /// An active specialization lost one or more required capabilities on upgrade.
    ActiveCapabilityDropped {
        /// Specialization entry identifier.
        entry_id: String,
        /// Capabilities newly missing in candidate.
        dropped_capabilities: BTreeSet<String>,
        /// True when the specialization pre-flight regressed from `passes() == true`
        /// to `passes() == false`.
        broke_passing_preflight: bool,
    },
    /// An active specialization regained one or more previously missing capabilities.
    ActiveCapabilityRestored {
        /// Specialization entry identifier.
        entry_id: String,
        /// Capabilities no longer missing in candidate.
        restored_capabilities: BTreeSet<String>,
    },
    /// A specialization present in baseline was removed in candidate.
    SpecializationRemoved {
        /// Specialization entry identifier.
        entry_id: String,
        /// Whether it was active on the evaluating platform.
        was_active_here: bool,
        /// Its divergence severity in baseline.
        previous_divergence: DivergenceSeverity,
    },
    /// A new specialization appeared in candidate.
    SpecializationAdded {
        /// Specialization entry identifier.
        entry_id: String,
        /// Whether it activates on the evaluating platform.
        active_here: bool,
        /// Its declared divergence severity.
        divergence: DivergenceSeverity,
    },
    /// A specialization's divergence severity escalated.
    DivergenceSeverityEscalated {
        /// Specialization entry identifier.
        entry_id: String,
        /// Baseline divergence severity.
        before: DivergenceSeverity,
        /// Candidate divergence severity (`> before`).
        after: DivergenceSeverity,
    },
    /// A specialization's divergence severity was reduced.
    DivergenceSeverityReduced {
        /// Specialization entry identifier.
        entry_id: String,
        /// Baseline divergence severity.
        before: DivergenceSeverity,
        /// Candidate divergence severity (`< before`).
        after: DivergenceSeverity,
    },
    /// Recorded `other_platform_behavior` or `affects_other_platforms` changed.
    OtherPlatformBehaviorChanged {
        /// Specialization entry identifier.
        entry_id: String,
        /// Target platform of the other-platform specialization.
        platform: String,
        /// Previous `other_platform_behavior` description.
        before: String,
        /// Updated `other_platform_behavior` description.
        after: String,
    },
    /// World lost `identical_core_rules == true` guarantee.
    IdenticalCoreRulesLost,
    /// World newly requires a blocking `rules-divergent` interstitial.
    BlockingInterstitialIntroduced,
}

impl ParityDriftFinding {
    /// Severity level of this finding.
    #[must_use]
    pub const fn severity(&self) -> ParityDriftSeverity {
        match self {
            Self::PlatformMismatch { .. }
            | Self::EpochRegression { .. }
            | Self::SameEpochDeclarationEquivocation { .. }
            | Self::IdenticalCoreRulesLost
            | Self::BlockingInterstitialIntroduced
            | Self::ActiveCapabilityDropped {
                broke_passing_preflight: true,
                ..
            } => ParityDriftSeverity::Blocking,
            Self::ActiveCapabilityDropped {
                broke_passing_preflight: false,
                ..
            }
            | Self::SpecializationRemoved { .. }
            | Self::OtherPlatformBehaviorChanged { .. } => ParityDriftSeverity::Warning,
            Self::SpecializationAdded { divergence, .. } => {
                if matches!(divergence, DivergenceSeverity::RulesDivergent) {
                    ParityDriftSeverity::Blocking
                } else {
                    ParityDriftSeverity::Informational
                }
            }
            Self::DivergenceSeverityEscalated { after, .. } => {
                if matches!(after, DivergenceSeverity::RulesDivergent) {
                    ParityDriftSeverity::Blocking
                } else {
                    ParityDriftSeverity::Warning
                }
            }
            Self::ManifestDigestChanged { .. }
            | Self::ActiveCapabilityRestored { .. }
            | Self::DivergenceSeverityReduced { .. } => ParityDriftSeverity::Informational,
        }
    }

    /// True iff this finding represents a parity regression (`Warning` or `Blocking`).
    #[must_use]
    pub const fn is_regression(&self) -> bool {
        matches!(
            self.severity(),
            ParityDriftSeverity::Warning | ParityDriftSeverity::Blocking
        )
    }
}

/// Deterministic parity-drift report comparing two platform snapshots (`IDEA-0652`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParityDriftReport {
    /// Platform name evaluated.
    pub platform: String,
    /// Baseline [`PlatformDeclaration::epoch`].
    pub baseline_epoch: u64,
    /// Candidate [`PlatformDeclaration::epoch`].
    pub candidate_epoch: u64,
    /// Baseline [`SpecializationManifest`] SHA-256 digest.
    pub baseline_manifest_digest: [u8; 32],
    /// Candidate [`SpecializationManifest`] SHA-256 digest.
    pub candidate_manifest_digest: [u8; 32],
    /// Maximum severity across all findings (`ParityDriftSeverity::None` if empty).
    pub highest_severity: ParityDriftSeverity,
    /// Deterministically sorted findings.
    pub findings: Vec<ParityDriftFinding>,
}

impl ParityDriftReport {
    /// True iff any drift finding was recorded.
    #[must_use]
    pub const fn has_drift(&self) -> bool {
        !self.findings.is_empty()
    }

    /// True iff at least one regression (`Warning` or `Blocking`) was recorded.
    #[must_use]
    pub fn has_regressions(&self) -> bool {
        self.findings.iter().any(ParityDriftFinding::is_regression)
    }

    /// True iff any finding reached [`ParityDriftSeverity::Blocking`].
    #[must_use]
    pub const fn requires_blocking_action(&self) -> bool {
        matches!(self.highest_severity, ParityDriftSeverity::Blocking)
    }

    /// Render a deterministic, single-line-per-finding operator summary.
    /// Use the structured report for machine consumption.
    #[must_use]
    pub fn render_summary(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "[{}] parity drift epoch {} -> {} (severity: {:?}, findings: {})",
            parity_line_text(&self.platform),
            self.baseline_epoch,
            self.candidate_epoch,
            self.highest_severity,
            self.findings.len()
        );
        for finding in &self.findings {
            let _ = writeln!(
                out,
                "  - [{:?}] {}",
                finding.severity(),
                drift_finding_text(finding)
            );
        }
        out
    }
}

fn drift_finding_text(finding: &ParityDriftFinding) -> String {
    use ParityDriftFinding as Finding;

    fn names(capabilities: &BTreeSet<String>) -> String {
        capabilities
            .iter()
            .map(|capability| parity_line_text(capability))
            .collect::<Vec<_>>()
            .join(", ")
    }

    match finding {
        Finding::PlatformMismatch {
            baseline_platform,
            candidate_platform,
        } => format!(
            "Platform changed from {} to {}.",
            parity_line_text(baseline_platform),
            parity_line_text(candidate_platform)
        ),
        Finding::EpochRegression {
            baseline_epoch,
            candidate_epoch,
        } => {
            format!("Declaration epoch moved backward from {baseline_epoch} to {candidate_epoch}.")
        }
        Finding::SameEpochDeclarationEquivocation {
            epoch,
            baseline_digest,
            candidate_digest,
        } => format!(
            "Epoch {epoch} names two declaration digests: {} and {}.",
            parity_line_text(baseline_digest),
            parity_line_text(candidate_digest)
        ),
        Finding::ManifestDigestChanged {
            baseline_digest,
            candidate_digest,
        } => format!(
            "Manifest digest changed from {} to {}.",
            to_hex(baseline_digest),
            to_hex(candidate_digest)
        ),
        Finding::ActiveCapabilityDropped {
            entry_id,
            dropped_capabilities,
            broke_passing_preflight,
        } => format!(
            "{} now lacks {}.{}",
            parity_line_text(entry_id),
            names(dropped_capabilities),
            if *broke_passing_preflight {
                " Preflight no longer passes."
            } else {
                ""
            }
        ),
        Finding::ActiveCapabilityRestored {
            entry_id,
            restored_capabilities,
        } => format!(
            "{} regained {}.",
            parity_line_text(entry_id),
            names(restored_capabilities)
        ),
        Finding::SpecializationRemoved {
            entry_id,
            was_active_here,
            previous_divergence,
        } => format!(
            "Removed {} ({} here, {}).",
            parity_line_text(entry_id),
            if *was_active_here {
                "active"
            } else {
                "inactive"
            },
            previous_divergence.wire_name()
        ),
        Finding::SpecializationAdded {
            entry_id,
            active_here,
            divergence,
        } => format!(
            "Added {} ({} here, {}).",
            parity_line_text(entry_id),
            if *active_here { "active" } else { "inactive" },
            divergence.wire_name()
        ),
        Finding::DivergenceSeverityEscalated {
            entry_id,
            before,
            after,
        } => format!(
            "{} divergence increased from {} to {}.",
            parity_line_text(entry_id),
            before.wire_name(),
            after.wire_name()
        ),
        Finding::DivergenceSeverityReduced {
            entry_id,
            before,
            after,
        } => format!(
            "{} divergence decreased from {} to {}.",
            parity_line_text(entry_id),
            before.wire_name(),
            after.wire_name()
        ),
        Finding::OtherPlatformBehaviorChanged {
            entry_id,
            platform,
            before,
            after,
        } => format!(
            "{} on {} changed from \"{}\" to \"{}\".",
            parity_line_text(entry_id),
            parity_line_text(platform),
            parity_line_text(before),
            parity_line_text(after)
        ),
        Finding::IdenticalCoreRulesLost => {
            "Core rules are no longer declared identical.".to_owned()
        }
        Finding::BlockingInterstitialIntroduced => {
            "Joining now requires a blocking confirmation step.".to_owned()
        }
    }
}

/// Compare two [`PlatformParitySnapshot`]s across shell/platform epochs and
/// return a deterministic [`ParityDriftReport`] (`IDEA-0652`).
#[must_use]
pub fn detect_parity_drift(
    baseline: &PlatformParitySnapshot,
    candidate: &PlatformParitySnapshot,
) -> ParityDriftReport {
    let mut findings = Vec::new();

    if baseline.platform != candidate.platform {
        findings.push(ParityDriftFinding::PlatformMismatch {
            baseline_platform: baseline.platform.clone(),
            candidate_platform: candidate.platform.clone(),
        });
    } else if candidate.declaration_epoch < baseline.declaration_epoch {
        findings.push(ParityDriftFinding::EpochRegression {
            baseline_epoch: baseline.declaration_epoch,
            candidate_epoch: candidate.declaration_epoch,
        });
    } else if candidate.declaration_epoch == baseline.declaration_epoch
        && baseline.declaration_digest != candidate.declaration_digest
    {
        findings.push(ParityDriftFinding::SameEpochDeclarationEquivocation {
            epoch: baseline.declaration_epoch,
            baseline_digest: baseline.declaration_digest.clone(),
            candidate_digest: candidate.declaration_digest.clone(),
        });
    }

    if baseline.manifest_digest != candidate.manifest_digest {
        findings.push(ParityDriftFinding::ManifestDigestChanged {
            baseline_digest: baseline.manifest_digest,
            candidate_digest: candidate.manifest_digest,
        });
    }

    if baseline.preflight.identical_core_rules && !candidate.preflight.identical_core_rules {
        findings.push(ParityDriftFinding::IdenticalCoreRulesLost);
    }
    if !baseline.preflight.requires_blocking_interstitial
        && candidate.preflight.requires_blocking_interstitial
    {
        findings.push(ParityDriftFinding::BlockingInterstitialIntroduced);
    }

    let base_active: BTreeMap<&str, &ActiveSpecialization> = baseline
        .preflight
        .active_here
        .iter()
        .map(|a| (a.id.as_str(), a))
        .collect();
    let cand_active: BTreeMap<&str, &ActiveSpecialization> = candidate
        .preflight
        .active_here
        .iter()
        .map(|a| (a.id.as_str(), a))
        .collect();

    let base_other: BTreeMap<&str, &OtherPlatformSpecialization> = baseline
        .preflight
        .other_platforms
        .iter()
        .map(|o| (o.id.as_str(), o))
        .collect();
    let cand_other: BTreeMap<&str, &OtherPlatformSpecialization> = candidate
        .preflight
        .other_platforms
        .iter()
        .map(|o| (o.id.as_str(), o))
        .collect();

    let mut all_ids: BTreeSet<&str> = BTreeSet::new();
    all_ids.extend(base_active.keys().copied());
    all_ids.extend(cand_active.keys().copied());
    all_ids.extend(base_other.keys().copied());
    all_ids.extend(cand_other.keys().copied());

    let broke_passing = baseline.preflight.passes() && !candidate.preflight.passes();

    for id in all_ids {
        match (
            base_active.get(id),
            cand_active.get(id),
            base_other.get(id),
            cand_other.get(id),
        ) {
            (Some(b), Some(c), _, _) => {
                let dropped: BTreeSet<String> = c
                    .missing_capabilities
                    .difference(&b.missing_capabilities)
                    .cloned()
                    .collect();
                if !dropped.is_empty() {
                    findings.push(ParityDriftFinding::ActiveCapabilityDropped {
                        entry_id: id.to_owned(),
                        dropped_capabilities: dropped,
                        broke_passing_preflight: broke_passing,
                    });
                }
                let restored: BTreeSet<String> = b
                    .missing_capabilities
                    .difference(&c.missing_capabilities)
                    .cloned()
                    .collect();
                if !restored.is_empty() {
                    findings.push(ParityDriftFinding::ActiveCapabilityRestored {
                        entry_id: id.to_owned(),
                        restored_capabilities: restored,
                    });
                }
                if c.divergence > b.divergence {
                    findings.push(ParityDriftFinding::DivergenceSeverityEscalated {
                        entry_id: id.to_owned(),
                        before: b.divergence,
                        after: c.divergence,
                    });
                } else if c.divergence < b.divergence {
                    findings.push(ParityDriftFinding::DivergenceSeverityReduced {
                        entry_id: id.to_owned(),
                        before: b.divergence,
                        after: c.divergence,
                    });
                }
            }
            (None, None, Some(b), Some(c)) => {
                if c.divergence > b.divergence {
                    findings.push(ParityDriftFinding::DivergenceSeverityEscalated {
                        entry_id: id.to_owned(),
                        before: b.divergence,
                        after: c.divergence,
                    });
                } else if c.divergence < b.divergence {
                    findings.push(ParityDriftFinding::DivergenceSeverityReduced {
                        entry_id: id.to_owned(),
                        before: b.divergence,
                        after: c.divergence,
                    });
                }
                if b.other_platform_behavior != c.other_platform_behavior
                    || b.affects_other_platforms != c.affects_other_platforms
                    || b.platform != c.platform
                {
                    findings.push(ParityDriftFinding::OtherPlatformBehaviorChanged {
                        entry_id: id.to_owned(),
                        platform: c.platform.clone(),
                        before: b.other_platform_behavior.clone(),
                        after: c.other_platform_behavior.clone(),
                    });
                }
            }
            (Some(b), None, _, None) => {
                findings.push(ParityDriftFinding::SpecializationRemoved {
                    entry_id: id.to_owned(),
                    was_active_here: true,
                    previous_divergence: b.divergence,
                });
            }
            (None, None, Some(b), None) => {
                findings.push(ParityDriftFinding::SpecializationRemoved {
                    entry_id: id.to_owned(),
                    was_active_here: false,
                    previous_divergence: b.divergence,
                });
            }
            (None, Some(c), None, _) => {
                findings.push(ParityDriftFinding::SpecializationAdded {
                    entry_id: id.to_owned(),
                    active_here: true,
                    divergence: c.divergence,
                });
            }
            (None, None, None, Some(c)) => {
                findings.push(ParityDriftFinding::SpecializationAdded {
                    entry_id: id.to_owned(),
                    active_here: false,
                    divergence: c.divergence,
                });
            }
            (Some(b), None, _, Some(c)) => {
                // Moved from active_here to other_platforms.
                findings.push(ParityDriftFinding::SpecializationRemoved {
                    entry_id: id.to_owned(),
                    was_active_here: true,
                    previous_divergence: b.divergence,
                });
                findings.push(ParityDriftFinding::SpecializationAdded {
                    entry_id: id.to_owned(),
                    active_here: false,
                    divergence: c.divergence,
                });
            }
            (None, Some(c), Some(b), _) => {
                // Moved from other_platforms to active_here.
                findings.push(ParityDriftFinding::SpecializationRemoved {
                    entry_id: id.to_owned(),
                    was_active_here: false,
                    previous_divergence: b.divergence,
                });
                findings.push(ParityDriftFinding::SpecializationAdded {
                    entry_id: id.to_owned(),
                    active_here: true,
                    divergence: c.divergence,
                });
            }
            (None, None, None, None) => {}
        }
    }

    findings.sort();
    findings.dedup();

    let highest_severity = findings
        .iter()
        .map(ParityDriftFinding::severity)
        .max()
        .unwrap_or(ParityDriftSeverity::None);

    ParityDriftReport {
        platform: candidate.platform.clone(),
        baseline_epoch: baseline.declaration_epoch,
        candidate_epoch: candidate.declaration_epoch,
        baseline_manifest_digest: baseline.manifest_digest,
        candidate_manifest_digest: candidate.manifest_digest,
        highest_severity,
        findings,
    }
}

/// Convenience helper evaluating parity drift directly from baseline and
/// candidate `(manifest, declaration)` pairs (`IDEA-0652`).
#[must_use]
pub fn detect_upgrade_parity_drift(
    baseline_manifest: &SpecializationManifest,
    baseline_declaration: &PlatformDeclaration,
    candidate_manifest: &SpecializationManifest,
    candidate_declaration: &PlatformDeclaration,
) -> ParityDriftReport {
    let baseline = PlatformParitySnapshot::capture(baseline_manifest, baseline_declaration);
    let candidate = PlatformParitySnapshot::capture(candidate_manifest, candidate_declaration);
    detect_parity_drift(&baseline, &candidate)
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
        assert_eq!(
            on_world.highest_divergence,
            DivergenceSeverity::FeatureExtended
        );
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
    fn parity_card_keeps_multiline_descriptions_in_their_original_rows() {
        let mut manifest = parse_specializations_toml(SAMPLE_TOML).unwrap();
        manifest.entries[0].summary = "Résumé\nLocale\tpreview".to_owned();
        manifest.entries[0].other_platform_behavior = "Read inline\u{2028}after saving".to_owned();
        validate_specializations(&manifest, None, &PROVIDER_REGISTRY).unwrap();
        let bytes = manifest.canonical_bytes();
        let offered = BTreeSet::from(["fs.sandbox.write".to_owned()]);
        let active = evaluate_specializations(&manifest, "roc-world", &offered);
        assert!(active.passes());
        let active_card = active.render_parity_card("Notes\nPreview");
        assert_eq!(active_card.lines().count(), 2);
        assert!(active_card.contains("world Notes Preview"));
        assert!(active_card.contains("Résumé Locale preview"));

        let other = evaluate_specializations(&manifest, "roc-web-wasm", &offered);
        let other_card = other.render_parity_card("Notes");
        assert_eq!(other_card.lines().count(), 2);
        assert!(other_card.contains("Here: Read inline after saving"));
        assert_eq!(other.manifest_digest, manifest.digest());
        assert_eq!(manifest.canonical_bytes(), bytes);
    }

    #[test]
    fn parity_card_preserves_natural_rtl_text_without_embedded_controls() {
        let mut manifest = parse_specializations_toml(SAMPLE_TOML).unwrap();
        manifest.entries[0].summary = "العربية\u{061c}\nRésumé".to_owned();
        manifest.entries[0].other_platform_behavior = "\u{2068}العربية\u{2069} inline".to_owned();
        let original = manifest.canonical_bytes();
        let offered = BTreeSet::from(["fs.sandbox.write".to_owned()]);
        let active = evaluate_specializations(&manifest, "roc-world", &offered);
        let other = evaluate_specializations(&manifest, "roc-web-wasm", &offered);
        assert!(active.passes() && other.passes());
        let active_card = active.render_parity_card("ملاحظات\u{200f}");
        assert!(active_card.contains("world ملاحظات —"));
        assert!(active_card.contains("العربية Résumé"));
        let other_card = other.render_parity_card("Notes");
        assert!(other_card.contains("Here: العربية inline"));
        assert_eq!(manifest.canonical_bytes(), original);
    }

    #[test]
    fn missing_specialization_capability_blocks_only_the_selected_host() {
        let manifest = parse_specializations_toml(SAMPLE_TOML).unwrap();
        validate_specializations(&manifest, None, &PROVIDER_REGISTRY).unwrap();
        let offered = BTreeSet::from(["Screen".to_owned()]);
        let missing = BTreeSet::from(["fs.sandbox.write".to_owned()]);

        let local = evaluate_specializations(&manifest, "roc-world", &offered);
        assert!(!local.passes());
        assert_eq!(local.active_here.len(), 1);
        assert_eq!(local.active_here[0].id, "local-export-folder");
        assert_eq!(local.active_here[0].missing_capabilities, missing);
        assert_eq!(local.missing_capabilities, missing);
        assert!(!local.requires_blocking_interstitial);

        let portable = evaluate_specializations(&manifest, "roc-web-wasm", &offered);
        assert!(portable.passes());
        assert!(portable.active_here.is_empty());
        assert!(portable.missing_capabilities.is_empty());
        assert_eq!(portable.other_platforms.len(), 1);
        assert_eq!(portable.other_platforms[0].id, "local-export-folder");
        assert_eq!(portable.manifest_digest, local.manifest_digest);
    }

    #[test]
    fn canonical_order_stabilizes_active_and_other_parity_disclosures() {
        let mut manifest = parse_specializations_toml(SAMPLE_TOML).unwrap();
        let sample = manifest.entries[0].clone();
        manifest.entries = [
            ("z-local", "roc-world"),
            ("y-web", "roc-web-wasm"),
            ("a-local", "roc-world"),
            ("b-web", "roc-web-wasm"),
        ]
        .into_iter()
        .map(|(id, platform)| SpecializationEntry {
            id: id.to_owned(),
            platform: platform.to_owned(),
            ..sample.clone()
        })
        .collect();
        validate_specializations(&manifest, None, &PROVIDER_REGISTRY).unwrap();
        let mut reordered = manifest.clone();
        reordered.entries.reverse();
        assert_eq!(manifest.digest(), reordered.digest());

        let offered = BTreeSet::from(["fs.sandbox.write".to_owned()]);
        let first = evaluate_specializations(&manifest, "roc-world", &offered);
        let reversed = evaluate_specializations(&reordered, "roc-world", &offered);
        assert_eq!(first, reversed);
        assert_eq!(
            first
                .active_here
                .iter()
                .map(|row| row.id.as_str())
                .collect::<Vec<_>>(),
            ["a-local", "z-local"],
        );
        assert_eq!(
            first
                .other_platforms
                .iter()
                .map(|row| row.id.as_str())
                .collect::<Vec<_>>(),
            ["b-web", "y-web"],
        );
        assert_eq!(
            first.render_parity_card("fixture"),
            reversed.render_parity_card("fixture"),
        );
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

    #[test]
    fn reordered_entries_and_capabilities_produce_identical_digest_and_zero_drift() {
        let toml_ab = r#"
[specializations]
schema_version = 1
portable_core = "semantic/1"
default_equivalence = "identical-rules"

[[specializations.entries]]
id = "alpha-export"
platform = "roc-world"
kind = "local-fs-access"
divergence = "feature-extended"
summary = "Writes exported notes locally."
affects_other_platforms = false
other_platform_behavior = "Inline view on other platforms."
requires_capabilities = ["fs.sandbox.write", "Screen"]

[[specializations.entries]]
id = "beta-audio"
platform = "roc-world"
kind = "kitty-graphics"
divergence = "cosmetic-only"
summary = "Optional audio cue on save."
affects_other_platforms = false
other_platform_behavior = "Silent visual indicator."
requires_capabilities = ["Screen", "Key"]
"#;

        let toml_ba = r#"
[specializations]
schema_version = 1
portable_core = "semantic/1"
default_equivalence = "identical-rules"

[[specializations.entries]]
id = "beta-audio"
platform = "roc-world"
kind = "kitty-graphics"
divergence = "cosmetic-only"
summary = "Optional audio cue on save."
affects_other_platforms = false
other_platform_behavior = "Silent visual indicator."
requires_capabilities = ["Key", "Screen"]

[[specializations.entries]]
id = "alpha-export"
platform = "roc-world"
kind = "local-fs-access"
divergence = "feature-extended"
summary = "Writes exported notes locally."
affects_other_platforms = false
other_platform_behavior = "Inline view on other platforms."
requires_capabilities = ["Screen", "fs.sandbox.write"]
"#;

        let manifest_ab = parse_specializations_toml(toml_ab).unwrap();
        let manifest_ba = parse_specializations_toml(toml_ba).unwrap();
        validate_specializations(&manifest_ab, None, &PROVIDER_REGISTRY).unwrap();
        validate_specializations(&manifest_ba, None, &PROVIDER_REGISTRY).unwrap();

        assert_eq!(manifest_ab.canonical_bytes(), manifest_ba.canonical_bytes());
        assert_eq!(manifest_ab.digest(), manifest_ba.digest());

        let decl = crate::platform_declaration::roc_world_platform_declaration(
            crate::declaration::ProviderIdentity([9u8; 32]),
            1,
            1_700_000_000,
        );
        let snap_ab = PlatformParitySnapshot::capture(&manifest_ab, &decl);
        let snap_ba = PlatformParitySnapshot::capture(&manifest_ba, &decl);
        assert_eq!(snap_ab.manifest_digest, snap_ba.manifest_digest);

        let report = detect_parity_drift(&snap_ab, &snap_ba);
        assert!(!report.has_drift(), "expected no drift, got {report:?}");
        assert_eq!(report.highest_severity, ParityDriftSeverity::None);
        assert_eq!(report.findings, Vec::new());
    }

    #[test]
    fn rejects_whitespace_in_entry_id_or_platform() {
        // A padded platform would validate yet never equal the client
        // platform during evaluation, so its required capabilities would
        // stop blocking (fail-open). A padded id would bypass the
        // duplicate-id check. Both must be refused at validation.
        for (id, platform, field) in [
            ("local-export-folder", " roc-world", "platform"),
            ("local-export-folder", "roc world", "platform"),
            (" local-export-folder", "roc-world", "id"),
            ("local export folder", "roc-world", "id"),
        ] {
            let toml_str = format!(
                r#"
[specializations]
schema_version = 1
portable_core = "semantic/1"
default_equivalence = "identical-rules"

[[specializations.entries]]
id = "{id}"
platform = "{platform}"
kind = "local-fs-access"
divergence = "feature-extended"
summary = "Writes exported notes locally."
affects_other_platforms = false
other_platform_behavior = "Inline view on other platforms."
requires_capabilities = ["fs.sandbox.write"]
"#
            );
            let manifest = parse_specializations_toml(&toml_str).unwrap();
            assert!(
                matches!(
                    validate_specializations(&manifest, None, &PROVIDER_REGISTRY),
                    Err(SpecializationError::NonCanonicalField { field: f, .. }) if f == field
                ),
                "id={id:?} platform={platform:?} must be rejected"
            );
        }
    }

    #[test]
    fn parity_drift_summary_is_ordered_readable_and_keeps_authored_fields_on_one_line() {
        let report = ParityDriftReport {
            platform: "term\nprofile".to_owned(),
            baseline_epoch: 3,
            candidate_epoch: 4,
            baseline_manifest_digest: [0; 32],
            candidate_manifest_digest: [1; 32],
            highest_severity: ParityDriftSeverity::Blocking,
            findings: vec![
                ParityDriftFinding::ActiveCapabilityDropped {
                    entry_id: "seating".to_owned(),
                    dropped_capabilities: BTreeSet::from(["Focus".to_owned(), "Input".to_owned()]),
                    broke_passing_preflight: true,
                },
                ParityDriftFinding::OtherPlatformBehaviorChanged {
                    entry_id: "captions".to_owned(),
                    platform: "web".to_owned(),
                    before: "station\nbell".to_owned(),
                    after: "جرس\u{2028}المحطة".to_owned(),
                },
            ],
        };
        let summary = report.render_summary();
        assert_eq!(
            summary.lines().collect::<Vec<_>>(),
            [
                "[term profile] parity drift epoch 3 -> 4 (severity: Blocking, findings: 2)",
                "  - [Blocking] seating now lacks Focus, Input. Preflight no longer passes.",
                "  - [Warning] captions on web changed from \"station bell\" to \"جرس المحطة\".",
            ]
        );
    }

    #[test]
    fn parity_drift_summary_renders_manifest_digests_instead_of_debug_arrays() {
        let line = drift_finding_text(&ParityDriftFinding::ManifestDigestChanged {
            baseline_digest: [0xaa; 32],
            candidate_digest: [0xbb; 32],
        });
        assert_eq!(
            line,
            format!(
                "Manifest digest changed from {} to {}.",
                "aa".repeat(32),
                "bb".repeat(32)
            )
        );
    }

    #[test]
    fn specialization_manifest_and_severity_query_helpers_work() {
        assert!(EquivalenceMode::IdenticalRules.is_identical_rules());
        assert!(!EquivalenceMode::IdenticalRules.is_platform_divergent());
        assert!(EquivalenceMode::PlatformDivergent.is_platform_divergent());

        assert!(DivergenceSeverity::CosmeticOnly.is_cosmetic());
        assert!(!DivergenceSeverity::CosmeticOnly.is_rules_divergent());
        assert!(DivergenceSeverity::RulesDivergent.is_rules_divergent());

        let manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::PlatformDivergent,
            entries: vec![
                SpecializationEntry {
                    id: "kitty-gfx".to_owned(),
                    platform: "roc-world".to_owned(),
                    kind: SpecializationKind::KittyGraphics,
                    divergence: DivergenceSeverity::CosmeticOnly,
                    summary: "Crisp sprites".to_owned(),
                    affects_other_platforms: false,
                    other_platform_behavior: "ASCII glyphs".to_owned(),
                    requires_capabilities: vec![],
                    params: BTreeMap::new(),
                },
                SpecializationEntry {
                    id: "local-save".to_owned(),
                    platform: "roc-world".to_owned(),
                    kind: SpecializationKind::LocalFsAccess,
                    divergence: DivergenceSeverity::RulesDivergent,
                    summary: "Offline save slot".to_owned(),
                    affects_other_platforms: true,
                    other_platform_behavior: "Session-only state".to_owned(),
                    requires_capabilities: vec![],
                    params: BTreeMap::new(),
                },
            ],
        };

        assert_eq!(manifest.entry_count(), 2);
        assert_eq!(manifest.entries_for_platform("roc-world").len(), 2);
        assert!(manifest.entries_for_platform("roc-web-wasm").is_empty());
        assert_eq!(
            manifest.max_divergence(),
            Some(DivergenceSeverity::RulesDivergent)
        );
        assert!(manifest.has_blocking_divergence());
    }

    #[test]
    fn specialization_preflight_and_drift_types_reject_unknown_fields() {
        let active = ActiveSpecialization {
            id: "spec-1".to_owned(),
            kind: SpecializationKind::RawCss,
            divergence: DivergenceSeverity::CosmeticOnly,
            summary: "ok".to_owned(),
            missing_capabilities: BTreeSet::new(),
        };
        let mut active_val = serde_json::to_value(&active).unwrap();
        assert_eq!(
            serde_json::from_value::<ActiveSpecialization>(active_val.clone()).unwrap(),
            active
        );
        active_val
            .as_object_mut()
            .unwrap()
            .insert("unexpected".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<ActiveSpecialization>(active_val).is_err());

        let other = OtherPlatformSpecialization {
            id: "spec-2".to_owned(),
            platform: "roc-web-wasm".to_owned(),
            kind: SpecializationKind::RawCss,
            divergence: DivergenceSeverity::CosmeticOnly,
            other_platform_behavior: "fallback".to_owned(),
            affects_other_platforms: false,
        };
        let mut other_val = serde_json::to_value(&other).unwrap();
        assert_eq!(
            serde_json::from_value::<OtherPlatformSpecialization>(other_val.clone()).unwrap(),
            other
        );
        other_val
            .as_object_mut()
            .unwrap()
            .insert("unexpected".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<OtherPlatformSpecialization>(other_val).is_err());

        let preflight = SpecializationPreflight {
            client_platform: "roc-world".to_owned(),
            highest_divergence: DivergenceSeverity::CosmeticOnly,
            identical_core_rules: true,
            requires_blocking_interstitial: false,
            active_here: vec![active],
            other_platforms: vec![other],
            missing_capabilities: BTreeSet::new(),
            manifest_digest: [7; 32],
        };
        let mut pf_val = serde_json::to_value(&preflight).unwrap();
        assert_eq!(
            serde_json::from_value::<SpecializationPreflight>(pf_val.clone()).unwrap(),
            preflight
        );
        pf_val
            .as_object_mut()
            .unwrap()
            .insert("waive_interstitial".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<SpecializationPreflight>(pf_val).is_err());

        let snap = PlatformParitySnapshot {
            platform: "roc-world".to_owned(),
            declaration_epoch: 1,
            declaration_digest: "aa".repeat(32),
            manifest_digest: [7; 32],
            preflight,
        };
        let mut snap_val = serde_json::to_value(&snap).unwrap();
        assert_eq!(
            serde_json::from_value::<PlatformParitySnapshot>(snap_val.clone()).unwrap(),
            snap
        );
        snap_val
            .as_object_mut()
            .unwrap()
            .insert("extra".to_owned(), serde_json::json!(1));
        assert!(serde_json::from_value::<PlatformParitySnapshot>(snap_val).is_err());

        let finding = ParityDriftFinding::EpochRegression {
            baseline_epoch: 2,
            candidate_epoch: 1,
        };
        let mut finding_val = serde_json::to_value(&finding).unwrap();
        assert_eq!(
            serde_json::from_value::<ParityDriftFinding>(finding_val.clone()).unwrap(),
            finding
        );
        finding_val
            .as_object_mut()
            .unwrap()
            .insert("suppressed".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<ParityDriftFinding>(finding_val).is_err());

        let report = ParityDriftReport {
            platform: "roc-world".to_owned(),
            baseline_epoch: 2,
            candidate_epoch: 1,
            baseline_manifest_digest: [7; 32],
            candidate_manifest_digest: [7; 32],
            highest_severity: ParityDriftSeverity::Blocking,
            findings: vec![finding],
        };
        let mut report_val = serde_json::to_value(&report).unwrap();
        assert_eq!(
            serde_json::from_value::<ParityDriftReport>(report_val.clone()).unwrap(),
            report
        );
        report_val
            .as_object_mut()
            .unwrap()
            .insert("override_gate".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<ParityDriftReport>(report_val).is_err());
    }
}
