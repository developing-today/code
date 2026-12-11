//! Feature-composition catalogue parsing, canonical CBOR + BLAKE3 identity
//! computation, and `--version` stamping (`#14056` S5).
//!
//! Implements the normative specification in
//! `pkgs/id/composition/composition-hash-spec.md`:
//!
//! ```text
//! identity = BLAKE3-256(canonical_cbor(canonical_manifest))
//! ```
//!
//! Map keys are encoded and sorted by their CBOR-encoded bytes via
//! [`id_core::canonical_cbor::encode_canonical`], and hashed with raw unkeyed
//! [`blake3::hash`] (lowercase 64-char hex). The `--version` stamp uses the
//! first 16 lowercase hex characters:
//!
//! ```text
//! composition <profile-or-custom>:<first-16-hex>
//! ```

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, bail, ensure};
use id_core::canonical_cbor::{Value as CborValue, encode_canonical};
use serde::Deserialize;

/// Embedded feature catalogue (`pkgs/id/composition/catalogue.toml`).
const EMBEDDED_CATALOGUE_TOML: &str = include_str!("../composition/catalogue.toml");

/// Embedded Rust toolchain pin (`pkgs/id/rust-toolchain.toml`).
const EMBEDDED_TOOLCHAIN_TOML: &str = include_str!("../rust-toolchain.toml");

/// Current canonical composition manifest schema version.
pub const MANIFEST_SCHEMA_VERSION: u64 = 1;

/// Number of lowercase hex characters emitted in the `--version` stamp prefix.
pub const VERSION_STAMP_HEX_LEN: usize = 16;

/// One resolved feature entry inside a [`CanonicalManifest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatureSpec {
    /// Catalogue feature handle (e.g., `"world-state"`, `"sandbox-exec"`).
    pub name: String,
    /// Owning seam crates at build time formatted as `"<crate>@<version>"`.
    pub crates: Vec<String>,
}

/// The canonical manifest structure hashed into a [`CompositionIdentity`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanonicalManifest {
    /// Manifest schema version (`1` today).
    pub schema: u64,
    /// Rust compilation target triple (e.g., `"x86_64-unknown-linux-gnu"`).
    pub target: String,
    /// Canonical profile name after alias resolution, or `None` for custom/profile-less builds.
    pub profile: Option<String>,
    /// Resolved opt-in catalogue features sorted by `name` in UTF-8 byte order.
    pub features: Vec<FeatureSpec>,
    /// 64-char lowercase hex `BLAKE3-256` digest of workspace `Cargo.lock` bytes.
    pub lockfile: String,
    /// Catalogue version (`catalogue_version` from `catalogue.toml`).
    pub catalogue: String,
    /// Pinned Rust toolchain channel (`[toolchain].channel` from `rust-toolchain.toml`).
    pub toolchain: String,
}

/// Canonical CBOR bytes and BLAKE3-256 identity derived from a [`CanonicalManifest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompositionIdentity {
    /// Normalized canonical manifest whose bytes were hashed.
    pub manifest: CanonicalManifest,
    /// Canonical CBOR encoding produced by [`id_core::canonical_cbor::encode_canonical`].
    pub canonical_cbor: Vec<u8>,
    /// Full 64-character lowercase hex `BLAKE3-256` digest of [`Self::canonical_cbor`].
    pub hash: String,
}

impl CompositionIdentity {
    /// First [`VERSION_STAMP_HEX_LEN`] (16) lowercase hex characters of [`Self::hash`].
    pub fn hash_prefix(&self) -> &str {
        self.hash.get(..VERSION_STAMP_HEX_LEN).unwrap_or(&self.hash)
    }

    /// Profile label displayed in `--version`: canonical profile name or `"custom"`.
    pub fn profile_label(&self) -> &str {
        self.manifest.profile.as_deref().unwrap_or("custom")
    }

    /// Format the `--version` composition stamp line:
    /// `composition <profile-or-custom>:<first-16-hex>`.
    pub fn stamp(&self) -> String {
        format!(
            "composition {}:{}",
            self.profile_label(),
            self.hash_prefix()
        )
    }
}

/// A single feature entry parsed from `composition/catalogue.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogueFeature {
    /// Catalogue handle name.
    pub name: String,
    /// Readiness status (`shipped`, `seam`, `designed`, or `placeholder`).
    pub status: String,
    /// Root Cargo feature name when wired in `pkgs/id/Cargo.toml`.
    pub tree: Option<String>,
    /// Compatibility alias names for `tree` in `pkgs/id/Cargo.toml`.
    pub tree_aliases: Vec<String>,
    /// Catalogue feature handles required transitively by this feature.
    pub requires: Vec<String>,
    /// Crate/feature forwarding targets (`crate/feature`, `crate`, or `dep:name`).
    pub forwards: Vec<String>,
    /// Exclusivity groups to which this feature belongs.
    pub groups: Vec<String>,
    /// Whether this feature is currently unconditional core code.
    pub unconditional: bool,
}

/// A named profile parsed from `composition/catalogue.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogueProfile {
    /// Canonical profile name (e.g., `"plain"`, `"headless"`, `"full"`).
    pub name: String,
    /// Alias names that resolve to [`Self::name`] before hashing (e.g., `"basement"`).
    pub aliases: Vec<String>,
    /// Optional base profile inherited by this profile.
    pub extends: Option<String>,
    /// Opt-in catalogue features declared directly by this profile.
    pub features: Vec<String>,
    /// Exclusivity group member overrides (`group_name -> feature_name`).
    pub group_select: BTreeMap<String, String>,
    /// Whether this profile is library-only (no binary artefact, e.g., `"embedded"`).
    pub library_only: bool,
}

/// Parsed representation of `pkgs/id/composition/catalogue.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalogue {
    /// Schema version of the catalogue document (`1` today).
    pub schema_version: u64,
    /// Semantic version of the catalogue contents (`"1.0.0"` today).
    pub catalogue_version: String,
    /// Root Cargo features forbidden from appearing in composition manifests.
    pub unrepresentable: Vec<String>,
    /// Feature entries keyed by catalogue handle.
    pub features: BTreeMap<String, CatalogueFeature>,
    /// Exclusivity groups keyed by group name (`group_name -> member handles`).
    pub groups: BTreeMap<String, Vec<String>>,
    /// Profiles keyed by canonical profile name.
    pub profiles: BTreeMap<String, CatalogueProfile>,
    /// Alias map (`alias -> canonical_profile_name`).
    pub alias_to_profile: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct RawCatalogue {
    schema_version: u64,
    catalogue_version: String,
    #[serde(default)]
    unrepresentable: Vec<String>,
    #[serde(default, rename = "feature")]
    features: Vec<RawFeature>,
    #[serde(default)]
    groups: BTreeMap<String, RawGroup>,
    #[serde(default, rename = "profile")]
    profiles: Vec<RawProfile>,
}

#[derive(Debug, Deserialize)]
struct RawFeature {
    name: String,
    status: String,
    #[serde(default)]
    tree: Option<String>,
    #[serde(default)]
    tree_aliases: Vec<String>,
    #[serde(default)]
    requires: Vec<String>,
    #[serde(default)]
    forwards: Vec<String>,
    #[serde(default)]
    groups: Vec<String>,
    #[serde(default)]
    unconditional: bool,
}

#[derive(Debug, Deserialize)]
struct RawGroup {
    #[serde(default)]
    members: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawProfile {
    name: String,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    extends: Option<String>,
    #[serde(default)]
    features: Vec<String>,
    #[serde(default)]
    group_select: BTreeMap<String, String>,
    #[serde(default)]
    library_only: bool,
}

#[derive(Debug, Deserialize)]
struct RawToolchainFile {
    toolchain: RawToolchainSection,
}

#[derive(Debug, Deserialize)]
struct RawToolchainSection {
    channel: String,
}

impl Catalogue {
    /// Parse a `catalogue.toml` document into a validated [`Catalogue`].
    pub fn parse(toml_str: &str) -> Result<Self> {
        let raw: RawCatalogue =
            toml::from_str(toml_str).context("failed to parse composition catalogue TOML")?;

        let mut features = BTreeMap::new();
        for f in raw.features {
            ensure!(
                !features.contains_key(&f.name),
                "duplicate feature `{}` in composition catalogue",
                f.name
            );
            features.insert(
                f.name.clone(),
                CatalogueFeature {
                    name: f.name,
                    status: f.status,
                    tree: f.tree,
                    tree_aliases: f.tree_aliases,
                    requires: f.requires,
                    forwards: f.forwards,
                    groups: f.groups,
                    unconditional: f.unconditional,
                },
            );
        }

        let mut groups = BTreeMap::new();
        for (group_name, group) in raw.groups {
            groups.insert(group_name, group.members);
        }

        let mut profiles = BTreeMap::new();
        for p in raw.profiles {
            ensure!(
                !profiles.contains_key(&p.name),
                "duplicate profile `{}` in composition catalogue",
                p.name
            );
            profiles.insert(
                p.name.clone(),
                CatalogueProfile {
                    name: p.name,
                    aliases: p.aliases,
                    extends: p.extends,
                    features: p.features,
                    group_select: p.group_select,
                    library_only: p.library_only,
                },
            );
        }

        let mut alias_to_profile = BTreeMap::new();
        for profile in profiles.values() {
            for alias in &profile.aliases {
                ensure!(
                    !profiles.contains_key(alias),
                    "profile alias `{alias}` collides with a canonical profile name"
                );
                ensure!(
                    !alias_to_profile.contains_key(alias),
                    "profile alias `{alias}` claimed by multiple profiles"
                );
                alias_to_profile.insert(alias.clone(), profile.name.clone());
            }
        }

        Ok(Self {
            schema_version: raw.schema_version,
            catalogue_version: raw.catalogue_version,
            unrepresentable: raw.unrepresentable,
            features,
            groups,
            profiles,
            alias_to_profile,
        })
    }

    /// Parse the embedded `pkgs/id/composition/catalogue.toml`.
    pub fn embedded() -> Result<Self> {
        Self::parse(EMBEDDED_CATALOGUE_TOML)
    }

    /// Resolve a canonical profile name or profile alias (e.g., `"basement"` -> `"headless"`).
    pub fn resolve_profile_name<'a>(&'a self, name: &'a str) -> Option<&'a str> {
        if let Some(profile) = self.profiles.get(name) {
            return Some(profile.name.as_str());
        }
        self.alias_to_profile.get(name).map(String::as_str)
    }

    /// Compute the transitive `requires` closure for a set of catalogue feature handles.
    pub fn feature_closure(&self, roots: &[&str]) -> Result<BTreeSet<String>> {
        let mut out = BTreeSet::new();
        let mut stack = Vec::new();
        for &root in roots {
            self.collect_closure(root, &mut stack, &mut out)?;
        }
        Ok(out)
    }

    fn collect_closure(
        &self,
        name: &str,
        stack: &mut Vec<String>,
        out: &mut BTreeSet<String>,
    ) -> Result<()> {
        if stack.iter().any(|entry| entry == name) {
            bail!(
                "feature requires cycle detected: {} -> {name}",
                stack.join(" -> ")
            );
        }
        let Some(feature) = self.features.get(name) else {
            bail!("unknown catalogue feature `{name}`");
        };
        if !out.insert(feature.name.clone()) {
            return Ok(());
        }
        stack.push(feature.name.clone());
        for req in &feature.requires {
            self.collect_closure(req, stack, out)?;
        }
        stack.pop();
        Ok(())
    }

    /// Resolve a profile (or alias) to its canonical name and full resolved feature set,
    /// including `extends` inheritance, transitive `requires`, and `group_select` swaps.
    pub fn resolve_profile_features(
        &self,
        profile_name: &str,
    ) -> Result<(String, BTreeSet<String>)> {
        let Some(canonical) = self.resolve_profile_name(profile_name) else {
            bail!("unknown composition profile `{profile_name}`");
        };
        let mut visited = Vec::new();
        let (features, _) = self.resolve_profile_inner(canonical, &mut visited)?;
        Ok((canonical.to_owned(), features))
    }

    fn resolve_profile_inner(
        &self,
        canonical_name: &str,
        visited: &mut Vec<String>,
    ) -> Result<(BTreeSet<String>, BTreeMap<String, String>)> {
        if visited.iter().any(|entry| entry == canonical_name) {
            bail!(
                "profile extends cycle detected: {} -> {canonical_name}",
                visited.join(" -> ")
            );
        }
        let Some(profile) = self.profiles.get(canonical_name) else {
            bail!("unknown composition profile `{canonical_name}`");
        };
        visited.push(profile.name.clone());

        let mut selected = BTreeSet::new();
        let mut group_select = BTreeMap::new();
        if let Some(base_name) = &profile.extends {
            let (base_features, base_groups) = self.resolve_profile_inner(base_name, visited)?;
            selected.extend(base_features);
            group_select.extend(base_groups);
        }
        for feat in &profile.features {
            selected.insert(feat.clone());
        }
        for (group, member) in &profile.group_select {
            group_select.insert(group.clone(), member.clone());
        }

        let roots: Vec<&str> = selected.iter().map(String::as_str).collect();
        let mut closed = self.feature_closure(&roots)?;

        for (group_name, selected_member) in &group_select {
            let Some(members) = self.groups.get(group_name) else {
                bail!("profile `{canonical_name}` selects unknown group `{group_name}`");
            };
            ensure!(
                members.iter().any(|m| m == selected_member),
                "profile `{canonical_name}` selects `{selected_member}` not in group `{group_name}`"
            );
            for member in members {
                if member != selected_member {
                    closed.remove(member);
                }
            }
            let member_closure = self.feature_closure(&[selected_member.as_str()])?;
            closed.extend(member_closure);
        }

        visited.pop();
        Ok((closed, group_select))
    }

    /// Match an active resolved feature set against non-`library_only` canonical profiles.
    ///
    /// Skips `library_only = true` profiles (such as `"embedded"`) so that an empty
    /// feature set uniquely matches `"plain"`.
    pub fn match_canonical_profile(
        &self,
        active_features: &BTreeSet<String>,
    ) -> Result<Option<String>> {
        for profile in self.profiles.values() {
            if profile.library_only {
                continue;
            }
            let (canonical_name, resolved) = self.resolve_profile_features(&profile.name)?;
            if resolved == *active_features {
                return Ok(Some(canonical_name));
            }
        }
        Ok(None)
    }

    /// Look up the catalogue feature handle corresponding to a root Cargo feature name
    /// (matching either `tree` or `tree_aliases`).
    pub fn feature_by_cargo_name(&self, cargo_feature: &str) -> Option<&CatalogueFeature> {
        self.features.values().find(|feature| {
            feature.tree.as_deref() == Some(cargo_feature)
                || feature
                    .tree_aliases
                    .iter()
                    .any(|alias| alias == cargo_feature)
        })
    }

    /// Compute the sorted, deduplicated `"<crate>@<version>"` list for a catalogue feature
    /// from its non-`dep:` `forwards` entries and `crate_versions`.
    pub fn crates_for_feature(
        &self,
        feature_name: &str,
        crate_versions: &BTreeMap<String, String>,
    ) -> Result<Vec<String>> {
        let Some(feature) = self.features.get(feature_name) else {
            bail!("unknown catalogue feature `{feature_name}`");
        };
        let mut crates = BTreeSet::new();
        for forward in &feature.forwards {
            if forward.starts_with("dep:") {
                continue;
            }
            let crate_name = forward
                .split_once('/')
                .map_or(forward.as_str(), |(crate_part, _)| crate_part);
            let Some(version) = crate_versions.get(crate_name) else {
                bail!(
                    "workspace crate `{crate_name}` referenced by feature `{feature_name}` \
                     is missing from workspace crate versions"
                );
            };
            crates.insert(format!("{crate_name}@{version}"));
        }
        Ok(crates.into_iter().collect())
    }

    /// Resolve a profile (with alias resolution) plus optional extra features into a
    /// [`CanonicalManifest`].
    pub fn resolve_manifest(
        &self,
        profile: Option<&str>,
        extra_features: &[&str],
        target: &str,
        lockfile: &str,
        toolchain: &str,
        crate_versions: &BTreeMap<String, String>,
    ) -> Result<CanonicalManifest> {
        let mut selected = BTreeSet::new();
        let canonical_profile = match profile {
            Some(name) => {
                let (canonical, profile_features) = self.resolve_profile_features(name)?;
                selected.extend(profile_features);
                Some(canonical)
            }
            None => None,
        };
        for &extra in extra_features {
            ensure!(
                !self.unrepresentable.iter().any(|u| u == extra),
                "unrepresentable feature `{extra}` cannot appear in a composition manifest"
            );
            selected.insert(extra.to_owned());
        }

        let roots: Vec<&str> = selected.iter().map(String::as_str).collect();
        let resolved_names = self.feature_closure(&roots)?;
        let mut features = Vec::with_capacity(resolved_names.len());
        for name in resolved_names {
            let crates = self.crates_for_feature(&name, crate_versions)?;
            features.push(FeatureSpec { name, crates });
        }

        Ok(CanonicalManifest {
            schema: MANIFEST_SCHEMA_VERSION,
            target: target.to_owned(),
            profile: canonical_profile,
            features,
            lockfile: lockfile.to_owned(),
            catalogue: self.catalogue_version.clone(),
            toolchain: toolchain.to_owned(),
        })
    }
}

fn validate_lockfile_hex(lockfile: &str) -> Result<()> {
    ensure!(
        lockfile.len() == 64
            && lockfile
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
        "composition manifest `lockfile` must be 64 lowercase hex characters, got `{lockfile}`"
    );
    Ok(())
}

fn normalize_manifest(manifest: &CanonicalManifest) -> Result<CanonicalManifest> {
    validate_lockfile_hex(&manifest.lockfile)?;

    let mut feature_map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for feat in &manifest.features {
        ensure!(
            !feature_map.contains_key(&feat.name),
            "duplicate feature `{}` in canonical manifest",
            feat.name
        );
        let crates: BTreeSet<String> = feat.crates.iter().cloned().collect();
        feature_map.insert(feat.name.clone(), crates);
    }

    let features = feature_map
        .into_iter()
        .map(|(name, crates)| FeatureSpec {
            name,
            crates: crates.into_iter().collect(),
        })
        .collect();

    Ok(CanonicalManifest {
        schema: manifest.schema,
        target: manifest.target.clone(),
        profile: manifest.profile.clone(),
        features,
        lockfile: manifest.lockfile.clone(),
        catalogue: manifest.catalogue.clone(),
        toolchain: manifest.toolchain.clone(),
    })
}

/// Encode a [`CanonicalManifest`] into canonical CBOR bytes using
/// [`id_core::canonical_cbor::encode_canonical`].
///
/// Features are sorted by `name` in UTF-8 byte order and each feature's `crates`
/// list is deduplicated and sorted in UTF-8 byte order. Map keys are sorted by
/// their encoded CBOR bytes per RFC 8949 §4.2.1.
pub fn encode_manifest_cbor(manifest: &CanonicalManifest) -> Result<Vec<u8>> {
    let normalized = normalize_manifest(manifest)?;
    let feature_values: Vec<CborValue> = normalized
        .features
        .iter()
        .map(|feat| {
            let crates = feat
                .crates
                .iter()
                .map(|c| CborValue::Text(c.clone()))
                .collect();
            CborValue::Map(vec![
                (
                    CborValue::Text("name".to_owned()),
                    CborValue::Text(feat.name.clone()),
                ),
                (
                    CborValue::Text("crates".to_owned()),
                    CborValue::Array(crates),
                ),
            ])
        })
        .collect();

    let profile_value = normalized
        .profile
        .as_ref()
        .map_or(CborValue::Null, |name| CborValue::Text(name.clone()));

    let root = CborValue::Map(vec![
        (
            CborValue::Text("schema".to_owned()),
            CborValue::UInt(normalized.schema),
        ),
        (
            CborValue::Text("target".to_owned()),
            CborValue::Text(normalized.target),
        ),
        (CborValue::Text("profile".to_owned()), profile_value),
        (
            CborValue::Text("features".to_owned()),
            CborValue::Array(feature_values),
        ),
        (
            CborValue::Text("lockfile".to_owned()),
            CborValue::Text(normalized.lockfile),
        ),
        (
            CborValue::Text("catalogue".to_owned()),
            CborValue::Text(normalized.catalogue),
        ),
        (
            CborValue::Text("toolchain".to_owned()),
            CborValue::Text(normalized.toolchain),
        ),
    ]);

    encode_canonical(&root).context("failed to encode canonical composition manifest CBOR")
}

/// Compute the canonical CBOR bytes and raw unkeyed `BLAKE3-256` identity for `manifest`.
pub fn compute_manifest_hash(manifest: &CanonicalManifest) -> Result<CompositionIdentity> {
    let normalized = normalize_manifest(manifest)?;
    let canonical_cbor = encode_manifest_cbor(&normalized)?;
    let hash = blake3::hash(&canonical_cbor).to_hex().to_string();
    Ok(CompositionIdentity {
        manifest: normalized,
        canonical_cbor,
        hash,
    })
}

/// Rust target triple captured at build time by `build.rs`.
pub const fn compiled_target() -> &'static str {
    env!("ID_BUILD_TARGET")
}

/// Lowercase 64-character `BLAKE3-256` digest of `pkgs/id/Cargo.lock` captured at build time.
pub const fn compiled_lockfile_hash() -> &'static str {
    env!("ID_LOCKFILE_BLAKE3")
}

/// Parse the pinned `[toolchain].channel` from the embedded `pkgs/id/rust-toolchain.toml`.
pub fn compiled_toolchain_channel() -> Result<String> {
    let parsed: RawToolchainFile = toml::from_str(EMBEDDED_TOOLCHAIN_TOML)
        .context("failed to parse embedded rust-toolchain.toml")?;
    ensure!(
        !parsed.toolchain.channel.is_empty(),
        "rust-toolchain.toml [toolchain].channel must not be empty"
    );
    Ok(parsed.toolchain.channel)
}

/// Parse the workspace crate version map emitted at build time by `build.rs`.
pub fn compiled_workspace_crate_versions() -> Result<BTreeMap<String, String>> {
    let raw = env!("ID_WORKSPACE_CRATE_VERSIONS");
    let mut out = BTreeMap::new();
    for entry in raw.split(',').filter(|s| !s.is_empty()) {
        let Some((name, version)) = entry.split_once('@') else {
            bail!("malformed ID_WORKSPACE_CRATE_VERSIONS entry `{entry}`");
        };
        out.insert(name.to_owned(), version.to_owned());
    }
    Ok(out)
}

/// Return the root Cargo features compiled into this `id` crate binary/library.
pub fn compiled_cargo_features() -> Vec<&'static str> {
    vec![
        #[cfg(feature = "world-state")]
        "world-state",
        #[cfg(feature = "sandbox-exec")]
        "sandbox-exec",
        #[cfg(feature = "web")]
        "web",
        #[cfg(feature = "ssh")]
        "ssh",
        #[cfg(feature = "dht")]
        "dht",
        #[cfg(feature = "currency-registry-postgres")]
        "currency-registry-postgres",
        #[cfg(feature = "currency-poc-tb")]
        "currency-poc-tb",
    ]
}

/// Compute the [`CompositionIdentity`] for the currently compiled `id` build.
///
/// Active root Cargo features are mapped onto the embedded `catalogue.toml`,
/// expanded through their transitive `requires` closure, paired with build-time
/// workspace crate versions, matched against non-`library_only` canonical
/// profiles (falling back to `None` / `"custom"`), and hashed with canonical
/// CBOR + raw unkeyed `BLAKE3-256`.
pub fn compiled_composition() -> Result<CompositionIdentity> {
    let catalogue = Catalogue::embedded()?;
    let toolchain = compiled_toolchain_channel()?;
    let crate_versions = compiled_workspace_crate_versions()?;
    let active_cargo = compiled_cargo_features();

    let mut has_unrepresentable = false;
    let mut catalogue_roots: Vec<&str> = Vec::new();
    for cargo_feat in active_cargo {
        if catalogue.unrepresentable.iter().any(|u| u == cargo_feat) {
            has_unrepresentable = true;
            continue;
        }
        let Some(entry) = catalogue.feature_by_cargo_name(cargo_feat) else {
            bail!(
                "compiled Cargo feature `{cargo_feat}` is not catalogued in composition/catalogue.toml"
            );
        };
        catalogue_roots.push(entry.name.as_str());
    }

    let resolved_names = catalogue.feature_closure(&catalogue_roots)?;
    let matched_profile = if has_unrepresentable {
        None
    } else {
        catalogue.match_canonical_profile(&resolved_names)?
    };

    let mut features = Vec::with_capacity(resolved_names.len());
    for name in resolved_names {
        let crates = catalogue.crates_for_feature(&name, &crate_versions)?;
        features.push(FeatureSpec { name, crates });
    }

    let manifest = CanonicalManifest {
        schema: MANIFEST_SCHEMA_VERSION,
        target: compiled_target().to_owned(),
        profile: matched_profile,
        features,
        lockfile: compiled_lockfile_hash().to_owned(),
        catalogue: catalogue.catalogue_version,
        toolchain,
    };

    compute_manifest_hash(&manifest)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::path::Path;

    fn hex_encode(bytes: &[u8]) -> String {
        use std::fmt::Write as _;
        let mut out = String::with_capacity(bytes.len() * 2);
        for b in bytes {
            let _ = write!(out, "{b:02x}");
        }
        out
    }

    #[test]
    fn golden_vector_reproduces_canonical_cbor_and_hash_byte_for_byte() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let golden_dir = manifest_dir.join("composition").join("golden");
        let inputs_json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(golden_dir.join("inputs.json")).unwrap())
                .unwrap();
        let expected_cbor_hex = std::fs::read_to_string(golden_dir.join("canonical.hex"))
            .unwrap()
            .trim()
            .to_owned();
        let expected_hash_hex = std::fs::read_to_string(golden_dir.join("hash.hex"))
            .unwrap()
            .trim()
            .to_owned();

        let features: Vec<FeatureSpec> = inputs_json["features"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| FeatureSpec {
                name: f["name"].as_str().unwrap().to_owned(),
                crates: f["crates"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| c.as_str().unwrap().to_owned())
                    .collect(),
            })
            .collect();

        let manifest = CanonicalManifest {
            schema: inputs_json["schema"].as_u64().unwrap(),
            target: inputs_json["target"].as_str().unwrap().to_owned(),
            profile: inputs_json["profile"].as_str().map(str::to_owned),
            features,
            lockfile: inputs_json["lockfile"].as_str().unwrap().to_owned(),
            catalogue: inputs_json["catalogue"].as_str().unwrap().to_owned(),
            toolchain: inputs_json["toolchain"].as_str().unwrap().to_owned(),
        };

        let identity = compute_manifest_hash(&manifest).unwrap();
        assert_eq!(identity.canonical_cbor.len(), 464);
        assert_eq!(hex_encode(&identity.canonical_cbor), expected_cbor_hex);
        assert_eq!(identity.hash, expected_hash_hex);
        assert_eq!(
            identity.stamp(),
            format!("composition headless:{}", &expected_hash_hex[..16])
        );
    }

    #[test]
    fn alias_basement_resolves_identically_to_headless_golden_vector() {
        let catalogue = Catalogue::embedded().unwrap();
        let crate_versions = compiled_workspace_crate_versions().unwrap();
        let zero_lock = "0".repeat(64);
        let toolchain = compiled_toolchain_channel().unwrap();

        let from_basement = catalogue
            .resolve_manifest(
                Some("basement"),
                &["store-turso", "dht"],
                "x86_64-unknown-linux-musl",
                &zero_lock,
                &toolchain,
                &crate_versions,
            )
            .unwrap();
        let from_headless = catalogue
            .resolve_manifest(
                Some("headless"),
                &["dht", "store-turso"],
                "x86_64-unknown-linux-musl",
                &zero_lock,
                &toolchain,
                &crate_versions,
            )
            .unwrap();

        let id_basement = compute_manifest_hash(&from_basement).unwrap();
        let id_headless = compute_manifest_hash(&from_headless).unwrap();

        assert_eq!(id_basement.manifest.profile.as_deref(), Some("headless"));
        assert_eq!(id_basement.canonical_cbor, id_headless.canonical_cbor);
        assert_eq!(id_basement.hash, id_headless.hash);

        let golden_hash = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("composition")
                .join("golden")
                .join("hash.hex"),
        )
        .unwrap()
        .trim()
        .to_owned();
        assert_eq!(id_basement.hash, golden_hash);
    }

    #[test]
    fn build_rs_lockfile_blake3_matches_blake3_crate_byte_for_byte() {
        let lockfile_bytes =
            std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.lock")).unwrap();
        let runtime_hash = blake3::hash(&lockfile_bytes).to_hex().to_string();
        assert_eq!(compiled_lockfile_hash(), runtime_hash);
    }

    #[test]
    fn empty_feature_set_uniquely_matches_plain_not_embedded() {
        let catalogue = Catalogue::embedded().unwrap();
        let empty = BTreeSet::new();
        assert_eq!(
            catalogue
                .match_canonical_profile(&empty)
                .unwrap()
                .as_deref(),
            Some("plain")
        );
    }

    #[test]
    fn compiled_composition_produces_valid_stamp() {
        let id = compiled_composition().unwrap();
        assert_eq!(id.hash.len(), 64);
        assert!(
            id.hash
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        );
        assert_eq!(id.hash_prefix().len(), 16);
        let stamp = id.stamp();
        assert!(stamp.starts_with("composition "));
        assert_eq!(
            stamp,
            format!("composition {}:{}", id.profile_label(), id.hash_prefix())
        );
    }
}
