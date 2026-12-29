//! App-folder manifests and host-side discovery.
//!
//! Symlink rule for app folders (resolve and contain): discovery
//! canonicalizes each candidate app folder and the apps root. A
//! candidate whose resolved path lies outside the canonicalized apps
//! root is reported as a named per-app error and is never registered,
//! so a symlinked folder cannot smuggle an external folder in as a
//! local app. A symlink whose resolved target stays inside the apps
//! root registers normally, under the symlink's own folder name.
//! The manifest file itself must resolve inside that app's canonical
//! folder; in-folder symlinks are supported, sibling/external targets
//! are rejected before discovery reads the manifest.
//! Symlinks *inside* a real app folder are dispositioned in the
//! Phase 4 table below (issue #4203).
//!
//! # Phase 4 disposition table (issue #4203, audit of #4202)
//!
//! Every `AppManifest` field and every `discover_apps` behaviour,
//! dispositioned against current code as: gated by a named rule,
//! deliberately ungated with the reason, or routed to a named owner.
//! "Gated" means `parse_app_manifest` (parse) or `discover_apps`
//! (discovery) rejects or reports the item with a named error.
//!
//! | Item | Disposition |
//! | --- | --- |
//! | `app.id` | Gated (parse): kebab-case (`is_kebab_id`) and equal to the folder name. |
//! | `app.name` | Gated (parse): non-blank only. Deliberately ungated beyond that: a display string no consumer keys on; padding is stored verbatim. |
//! | `app.version` | Gated (parse): non-blank only. Deliberately ungated beyond that: no semver rule; no consumer parses it. |
//! | `app.description` | Deliberately ungated: optional free display text; absent is legal. |
//! | `app.primary_genre` | Gated (parse): optional lowercase kebab-case slug (`is_valid_genre_slug`, 1..=32 ASCII bytes, matching `^[a-z0-9]+(?:-[a-z0-9]+)*$`); when `app.genres` is also non-empty, must equal `app.genres[0]`. |
//! | `app.genres` | Gated (parse): optional ordered list of at most 8 unique slugs (`is_valid_genre_slug`); omitted on serialization when empty; when `app.primary_genre` is set and `app.genres` is non-empty, `app.genres[0]` must equal `app.primary_genre`. |
//! | `program.kind` | Gated (parse): non-blank only. Vocabulary deliberately ungated: a free string with one checked-in value (`roc-world`); no enumeration until a second kind exists (required disposition 5). |
//! | `program.source` | Gated (parse): exactly one of `source`/`module_hash`; non-empty relative path, every component a plain name. Gated (discovery): the named path must exist in the folder. |
//! | `program.module_hash` | Gated (parse): exactly one of `source`/`module_hash`; 1 to 64 plain hex digits (the world-apply shape). |
//! | `interfaces.cli.commands` | Gated (parse): at least one of `cli`/`web` must be present unless the program explicitly declares only `roc-world` and no web bundle; a present `cli` needs at least one command; the one entry rule (non-blank, unpadded, no duplicates). |
//! | `interfaces.web.mode` | Gated (parse): exactly `adapter` or `direct`. |
//! | `interfaces.web.route` | Gated (parse): the web-path shape rule (`is_safe_web_path`); a manifest whose route equals its own socket is rejected (route and socket both bind the path). Gated (discovery): unique across the discovered set in the single route/socket namespace — a route colliding with a registered app's route or socket (and vice versa) is rejected; first folder in sort order wins, the loser is a named error. Host-table collisions are gated at the binding layer (disposition 6). |
//! | `interfaces.web.socket` | Gated (parse): the web-path shape rule when present; a manifest whose socket equals its own route is rejected (route and socket both bind the path). Gated (discovery): unique across the discovered set in the single route/socket namespace — a socket colliding with a registered app's socket or route (and vice versa) is rejected, same first-wins rule. |
//! | `interfaces.web.assets` | Gated (parse): the one entry rule plus folder confinement (`is_confined_relative_path`), as `resources.files`. Served (#14228) only as declared, resolved inside the canonical app folder, so a symlink out of the folder is refused at read time. |
//! | `interfaces.web.pages` | Gated (parse): exactly `multi` or `single` when present; absent means `multi`. |
//! | `capabilities.request` | Gated (parse): the one entry rule. Vocabulary deliberately ungated: capability names are an open vocabulary; the gate guarantees only the exact-match shape (non-blank, unpadded, distinct). |
//! | `resources.files` | Gated (parse): the one entry rule plus folder confinement: non-empty, relative, every component a plain name, no empty/`.`/`..` segment (`is_confined_relative_path`); glob segments are ordinary names. Empty `files = []` is deliberately legal (required disposition 2): the section is optional and packages nothing, and no consumer in this crate reads the list as a defect. |
//! | `curator` | Carried only (#18845): an optional table of `namespace`, `kinds` and `quota`, unknown fields rejected. Its values are checked against the curator's kinds by `id_platform_gemini::curator::CuratorDeclaration`, not here. |
//! | `bridge` | Carried only (#18845): an optional table of `namespace`, `kinds`, `quota`, `channels` and `capture_ttl_seconds`, unknown fields rejected. Its values are checked against the bridge's kinds and the IRC channel-name rules by `id_bridge_irc::bridge::BridgeDeclaration`, not here. |
//! | `assets` | Gated (parse, #21983): full BLAKE3 default-pack reference, unique named slots, closed kind/visibility, positive byte ceilings, MIME tokens, ordered positive dimensions, paired positive grid axes, and optional image alpha-coverage minimum. Missing visibility is local-only. Declarations only: no media admission, fetching, or visibility enforcement. Unsupported constraint fields are rejected. |
//! | `performance` and `assets.slots.performance` | Optional static ceilings for blob bytes, entities, audio sources and complexity tier. An absent section means no additional performance cutoff; absent individual fields are unbounded. Schema only: shells do not yet select fallbacks from these declarations. |
//! | Unknown fields, any level | Gated (parse): `deny_unknown_fields` on every struct; missing required fields fail the TOML parse. |
//! | Root read (discovery) | Gated: a root that cannot be canonicalized or read, missing included, is one named error entry naming the root, and zero apps; a readable empty root is zero apps and zero errors, so the three states stay distinguishable. |
//! | Entry filtering (discovery) | Immediate children only, no recursion. Non-directories and folders without `app.toml` are skipped silently, deliberately: not every folder is an app. An entry that errors while iterating is a named error, not a silent skip. |
//! | Per-app error isolation (discovery) | Gated: parse failure, containment failure, missing `program.source`, and duplicate route/socket each become a named per-app error and never stop the other folders from registering. |
//! | `program.source` existence check (discovery) | Existence only: `Path::exists` follows symlinks, including a symlink component inside the folder, and discovery never reads or executes through the path; see required disposition 1. |
//! | Sort order (discovery) | Folders are sorted by path before scanning; registration order is sort order, which is what makes first-wins for route/socket (and the structural `app.id` rule) deterministic. |
//!
//! ## The six required dispositions (#4203)
//!
//! 1. **Symlinks inside a real app folder.** Discovery-side rule:
//!    syntactic confinement only: `resources.files` entries and
//!    `program.source` are component-checked strings, and the source
//!    existence check follows symlinks without resolving or
//!    containing the target, because discovery opens neither path.
//!    Resolution confinement at read time belongs to the pack step,
//!    which is the named owner of the pack-time half: no pack step
//!    exists in this crate yet, and the one that is built (the
//!    packaging design's pack step) must resolve each named file
//!    inside the app folder before packaging or hashing it.
//! 2. **Empty `files = []`.** Deliberately legal; see the
//!    `resources.files` row. Recorded here so the posture is a
//!    decision, not an accident.
//! 3. **Route edge spellings.** Tightened in this audit:
//!    `is_safe_web_path` now rejects empty segments, so route `/`
//!    (no non-empty segment), a trailing slash (`/app/`), and
//!    doubled separators (`/a//b`) all fail the manifest gate for
//!    `route` and `socket` alike. Dot segments are rejected on the
//!    same rule (#5427): `/a/./b`, `/./a`, and `/a/.` normalize onto
//!    other paths, so they are alternate spellings, not new routes.
//!    `/` is additionally a host-registered route (disposition 6). Ordinary spellings
//!    (`/tic-tac-toe`, `/ws/world`) are unchanged.
//! 4. **App-`id` uniqueness.** Structural, no extra check added:
//!    `app.id` must equal the folder (entry) name, and one
//!    directory entry has one name, so two discovered apps cannot
//!    share an `id`. Two symlinks to one target cannot both
//!    register either: the manifest `id` can equal only one
//!    entry's name, and the other entry fails the id match with a
//!    named error.
//! 5. **`program.kind` vocabulary.** Disposition only; see the
//!    `program.kind` row. No enumeration without a second kind.
//! 6. **Uniqueness against the host's own routes.** Not a
//!    discovery gate: the host route table is owned by the binding
//!    layer, and the check lives there: `web::app_interface`
//!    rejects a declared route or socket that exactly or
//!    structurally collides with a host-registered route
//!    (`HOST_RESERVED_ROUTES`, issues #4779 and #4795), the layer
//!    the #2325 binding (PR #3894) created. Discovery keeps only
//!    the cross-app uniqueness it can see. No follow-up is filed:
//!    the gap #2325's scope left open was filed and landed as
//!    #4779/#4795, so the disposition is covered today.
//!
//! Consumer note (audit evidence): at audit time the only caller
//! of `discover_apps` is `commands::serve`, which logs each
//! discovered app's `id` and path and warns per error; no code in
//! this crate yet reads `resources.files`, executes
//! `program.source`, or binds a discovered app's route, which is
//! why the read/execute-time confinements above are assigned to
//! the steps that will.

#[cfg(test)]
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, ensure};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, collect_referenced_caps,
};
use id_caps::composition_purity::CompositionMode;
use id_caps::session_synth::{CapRequirementsToml, StorageScopePolicy, WorldPreflightManifest};
use id_caps::specialization::{SpecializationManifest, validate_specializations};
use id_caps::world_caps::{
    PROVIDER_REGISTRY, ProviderRegistry, PurityLevel, UNKNOWN_CAP_USAGE_KEY,
};
use serde::{Deserialize, Serialize};

/// The strict, version-one description of one unpacked app folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppManifest {
    pub app: AppInfo,
    #[serde(default)]
    pub interfaces: Interfaces,
    #[serde(default)]
    pub program: Option<Program>,
    #[serde(default)]
    pub capabilities: Option<Capabilities>,
    #[serde(default)]
    pub resources: Option<Resources>,
    /// Optional multi-platform support and purity declarations (`[platforms]`).
    #[serde(default)]
    pub platforms: Option<Platforms>,
    /// Optional accessibility declaration (`[accessibility]`, IDEA-0511):
    /// what the app requires of its participant, disclosed before they
    /// join. Audited against the app's sources by
    /// `pkgs/id/accessibility/gate.py`; the parser only carries it.
    #[serde(default)]
    pub accessibility: Option<Accessibility>,
    /// Optional curator declaration (`[curator]`, IDEA-0487, #18845):
    /// the creation grant a curator app asks for. Validated against the
    /// curator's kinds by `id_platform_gemini::curator`; the parser only
    /// carries it.
    #[serde(default)]
    pub curator: Option<Curator>,
    /// Optional bridge declaration (`[bridge]`, #18845): the channel
    /// source set and creation grant a bridge app asks for. Validated by
    /// `id_bridge_irc::bridge::BridgeDeclaration`; the parser only
    /// carries it.
    #[serde(default)]
    pub bridge: Option<Bridge>,
    /// Optional platform specialization declaration (`[specializations]`,
    /// `IDEA-0447` / `IDEA-0533`). Validated against [`PROVIDER_REGISTRY`]
    /// and `[platforms].supported`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specializations: Option<SpecializationManifest>,
    /// Optional structured purity and composition declaration (`[purity]`,
    /// `IDEA-0451` / `IDEA-0536`). Cross-checked against `platforms.purity`,
    /// `app.purity`, `app.default_composition_mode`, and `[capabilities.expr]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purity: Option<PurityDeclaration>,
    /// Optional app-wide static performance budget. Absence means no additional cutoff.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub performance: Option<PerformanceBudget>,
    /// Optional asset slot declarations; validated syntax, not admitted media.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assets: Option<Assets>,
}

/// Structured Track G purity declaration (`[purity]` in `app.toml`,
/// `IDEA-0451` / `IDEA-0536`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PurityDeclaration {
    /// Declared upper-bound Track G purity level.
    pub level: PurityLevel,
    /// Optional declared composition mode (`embed` or `integrate`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composition_mode: Option<CompositionMode>,
    /// Optional maximum envelope purity ceiling when embedding child apps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_envelope_level: Option<PurityLevel>,
}

/// App-declared slot contract subset (#21983). No blob is fetched or decoded here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Assets {
    pub default_pack: String,
    pub slots: Vec<AssetSlot>,
    /// Direct primary-to-fallback slot IDs; absence preserves the original loader contract.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fallbacks: BTreeMap<String, String>,
}

/// Optional static performance limits for an app or asset slot.
///
/// Missing limits are unbounded. An absent budget section therefore means
/// the host applies no additional performance cutoff based on this schema.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PerformanceBudget {
    /// Maximum encoded asset blob size in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_blob_bytes: Option<u64>,
    /// Maximum number of entities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_entity_count: Option<u32>,
    /// Maximum number of simultaneous audio sources.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_audio_sources: Option<u32>,
    /// Maximum shader/draw complexity supported by this declaration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub complexity_tier: Option<ComplexityTier>,
}

impl PerformanceBudget {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.max_blob_bytes != Some(0),
            "performance.max_blob_bytes must be positive when specified"
        );
        ensure!(
            self.max_entity_count != Some(0),
            "performance.max_entity_count must be positive when specified"
        );
        ensure!(
            self.max_audio_sources != Some(0),
            "performance.max_audio_sources must be positive when specified"
        );
        Ok(())
    }
}

/// Coarse shader/draw complexity classification for static budgets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComplexityTier {
    /// Minimal shader and draw complexity.
    Low,
    /// Moderate shader and draw complexity.
    Medium,
    /// High shader and draw complexity.
    High,
}

/// Closed media vocabulary from the Track F declaration contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    SpriteSheet,
    TilesetGrid,
    SingleImage,
    AudioCue,
    Palette,
    WordPack,
}

/// Declaration only: network resolution must enforce this in a future slice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AssetVisibility {
    #[default]
    LocalOnly,
    OptInPeers,
    WorldBroadcast,
}

/// Positive pixel dimension, either exact or inclusive `[min, max]`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AssetDimension {
    Exact(u32),
    Range([u32; 2]),
}

impl AssetDimension {
    fn is_valid(&self) -> bool {
        match self {
            Self::Exact(value) => *value > 0,
            Self::Range([min, max]) => *min > 0 && min <= max,
        }
    }
}

/// Static declarations, not proof that any media satisfies these limits.
/// Unsupported admission fields are rejected rather than silently ignored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetSlot {
    pub id: String,
    pub kind: AssetKind,
    #[serde(default)]
    pub visibility: AssetVisibility,
    pub mime_allow: Vec<String>,
    pub max_encoded_bytes: u64,
    pub max_decoded_bytes: u64,
    pub tile_width: Option<AssetDimension>,
    pub tile_height: Option<AssetDimension>,
    pub frame_width: Option<AssetDimension>,
    pub frame_height: Option<AssetDimension>,
    pub grid_cols: Option<u32>,
    pub grid_rows: Option<u32>,
    /// Minimum fraction of image pixels with nonzero alpha, in basis points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_alpha_coverage_bps: Option<u16>,
    /// Optional static performance limits for this slot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub performance: Option<PerformanceBudget>,
}

const FULL_ALPHA_COVERAGE_BPS: u16 = 10_000;

/// Reason an observed media description exceeds a slot's declared budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetMediaRefusal {
    Mime,
    EncodedBytes,
    DecodedBytes,
}

/// Independently measured geometry; an absent field is unknown, not zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObservedAssetGeometry {
    pub tile_width: Option<u32>,
    pub tile_height: Option<u32>,
    pub frame_width: Option<u32>,
    pub frame_height: Option<u32>,
    pub grid_cols: Option<u32>,
    pub grid_rows: Option<u32>,
}

/// First missing or incompatible observed field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetGeometryRefusal {
    TileWidth,
    TileHeight,
    FrameWidth,
    FrameHeight,
    GridColumns,
    GridRows,
}

/// Counts already measured by a host after decoding an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObservedAlphaCoverage {
    pub pixels: u64,
    pub nontransparent_pixels: u64,
}

/// Facts independently measured by a host; not declarations from the asset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObservedAssetMedia<'a> {
    pub mime: &'a str,
    pub encoded_bytes: u64,
    pub decoded_bytes: u64,
    pub geometry: ObservedAssetGeometry,
    pub alpha_coverage: Option<ObservedAlphaCoverage>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObservedAssetRefusal {
    Media(AssetMediaRefusal),
    Geometry(AssetGeometryRefusal),
    AlphaCoverage,
}

/// Refusal to create a slot-bound asset handle from host-measured media.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetAdmissionRefusal {
    /// At least one host-measured property violates the slot declaration.
    Observed(ObservedAssetRefusal),
}

/// Read-only bytes admitted against one declared asset slot.
///
/// The fields stay private so callers cannot construct this handle without
/// passing the slot's measured-media checks.
pub struct AdmittedAsset<'a> {
    slot_id: &'a str,
    bytes: &'a [u8],
    mime: &'a str,
    decoded_bytes: u64,
}

impl fmt::Debug for AdmittedAsset<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AdmittedAsset")
            .field("slot_id", &self.slot_id)
            .field("encoded_bytes", &self.bytes.len())
            .field("mime", &self.mime)
            .field("decoded_bytes", &self.decoded_bytes)
            .finish()
    }
}

impl AdmittedAsset<'_> {
    /// The declared slot that admitted these bytes.
    pub fn slot_id(&self) -> &str {
        self.slot_id
    }

    /// The immutable encoded media bytes.
    pub fn bytes(&self) -> &[u8] {
        self.bytes
    }

    /// The MIME type measured by the host.
    pub fn mime(&self) -> &str {
        self.mime
    }

    /// The decoded size measured by the host.
    pub fn decoded_bytes(&self) -> u64 {
        self.decoded_bytes
    }
}

/// Observed outer borders and inter-cell spacing in source image pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObservedImageGridSpacing {
    pub left: u32,
    pub right: u32,
    pub top: u32,
    pub bottom: u32,
    pub horizontal_gap: u32,
    pub vertical_gap: u32,
}

/// Refusal of a separately observed regular sprite or tile grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TightImageGridRefusal {
    UnsupportedSlot,
    Geometry(AssetGeometryRefusal),
    MissingGeometry,
    ImageWidth,
    ImageHeight,
}

impl AssetSlot {
    /// Admit bytes for this slot after the trusted host has measured the
    /// media. The encoded size is derived from `bytes`, so a stale or forged
    /// size in `observed` cannot bypass the declared encoded-byte ceiling.
    /// The host must enforce decoder allocation limits before measuring and
    /// calling this method.
    pub fn admit_host_measured_media<'a>(
        &'a self,
        bytes: &'a [u8],
        observed: ObservedAssetMedia<'a>,
    ) -> Result<AdmittedAsset<'a>, AssetAdmissionRefusal> {
        let encoded_bytes = u64::try_from(bytes.len()).map_err(|_| {
            AssetAdmissionRefusal::Observed(ObservedAssetRefusal::Media(
                AssetMediaRefusal::EncodedBytes,
            ))
        })?;
        let measured = ObservedAssetMedia {
            encoded_bytes,
            ..observed
        };
        self.check_observed_media(measured)
            .map_err(AssetAdmissionRefusal::Observed)?;
        Ok(AdmittedAsset {
            slot_id: &self.id,
            bytes,
            mime: observed.mime,
            decoded_bytes: observed.decoded_bytes,
        })
    }

    /// Compare all measured slot facts in one call: type and byte limits,
    /// then geometry and alpha coverage. Measure only after enforcing decode/allocation limits
    /// at the host; this comparison is not an admission or visibility check.
    ///
    /// # Errors
    /// Returns the first mismatch against this declaration.
    pub fn check_observed_media(
        &self,
        observed: ObservedAssetMedia<'_>,
    ) -> Result<(), ObservedAssetRefusal> {
        self.check_media_budget(
            observed.mime,
            observed.encoded_bytes,
            observed.decoded_bytes,
        )
        .map_err(ObservedAssetRefusal::Media)?;
        self.check_media_geometry(observed.geometry)
            .map_err(ObservedAssetRefusal::Geometry)?;
        match (self.min_alpha_coverage_bps, observed.alpha_coverage) {
            (Some(_), None) => Err(ObservedAssetRefusal::AlphaCoverage),
            (_, Some(sample))
                if sample.pixels == 0 || sample.nontransparent_pixels > sample.pixels =>
            {
                Err(ObservedAssetRefusal::AlphaCoverage)
            }
            (Some(minimum), Some(sample))
                if u128::from(sample.nontransparent_pixels)
                    * u128::from(FULL_ALPHA_COVERAGE_BPS)
                    < u128::from(sample.pixels) * u128::from(minimum) =>
            {
                Err(ObservedAssetRefusal::AlphaCoverage)
            }
            _ => Ok(()),
        }
    }

    /// Compare a tightly packed image with independently measured grid facts.
    ///
    /// This does not apply to padded, rotated, or irregular atlases. The host
    /// must bound its decoder separately and supply the actual image dimensions.
    ///
    /// # Errors
    /// Returns a slot, cell/grid, or full-image dimension mismatch.
    pub fn check_tight_image_grid(
        &self,
        observed: ObservedAssetGeometry,
        image_width: u32,
        image_height: u32,
    ) -> Result<(), TightImageGridRefusal> {
        self.check_padded_image_grid(
            observed,
            ObservedImageGridSpacing::default(),
            image_width,
            image_height,
        )
    }

    /// Compare a regular padded grid with independently measured image dimensions.
    ///
    /// Padding and the gap between adjacent cells are counted in source
    /// pixels. There is no gap beyond the last cell. Rotated, trimmed,
    /// and irregular atlases need a separate contract.
    ///
    /// # Errors
    /// Returns a slot, cell/grid, or full-image dimension mismatch.
    pub fn check_padded_image_grid(
        &self,
        observed: ObservedAssetGeometry,
        spacing: ObservedImageGridSpacing,
        image_width: u32,
        image_height: u32,
    ) -> Result<(), TightImageGridRefusal> {
        let (width, height) = match self.kind {
            AssetKind::TilesetGrid => (observed.tile_width, observed.tile_height),
            AssetKind::SpriteSheet => (observed.frame_width, observed.frame_height),
            _ => return Err(TightImageGridRefusal::UnsupportedSlot),
        };
        self.check_media_geometry(observed)
            .map_err(TightImageGridRefusal::Geometry)?;
        let (Some(width), Some(height), Some(cols), Some(rows)) =
            (width, height, observed.grid_cols, observed.grid_rows)
        else {
            return Err(TightImageGridRefusal::MissingGeometry);
        };
        let extent = |cell: u32, count: u32, gap: u32, start: u32, end: u32| {
            u128::from(cell) * u128::from(count)
                + u128::from(gap) * u128::from(count - 1)
                + u128::from(start)
                + u128::from(end)
        };
        if extent(
            width,
            cols,
            spacing.horizontal_gap,
            spacing.left,
            spacing.right,
        ) != u128::from(image_width)
        {
            return Err(TightImageGridRefusal::ImageWidth);
        }
        if extent(
            height,
            rows,
            spacing.vertical_gap,
            spacing.top,
            spacing.bottom,
        ) != u128::from(image_height)
        {
            return Err(TightImageGridRefusal::ImageHeight);
        }
        Ok(())
    }

    /// Compare separately measured geometry to declared slot limits.
    /// Does not decode media or infer dimensions from a file header.
    ///
    /// # Errors
    /// Returns the first field whose measurement is zero, missing when required,
    /// or outside the declared exact value or inclusive interval.
    pub fn check_media_geometry(
        &self,
        measured: ObservedAssetGeometry,
    ) -> Result<(), AssetGeometryRefusal> {
        use AssetGeometryRefusal::{
            FrameHeight, FrameWidth, GridColumns, GridRows, TileHeight, TileWidth,
        };
        for (constraint, value, refusal) in [
            (&self.tile_width, measured.tile_width, TileWidth),
            (&self.tile_height, measured.tile_height, TileHeight),
            (&self.frame_width, measured.frame_width, FrameWidth),
            (&self.frame_height, measured.frame_height, FrameHeight),
        ] {
            let fits = match (constraint, value) {
                (_, Some(0)) => false,
                (None, _) => true,
                (Some(AssetDimension::Exact(exact)), Some(value)) => value == *exact,
                (Some(AssetDimension::Range([min, max])), Some(value)) => {
                    *min > 0 && (*min..=*max).contains(&value)
                }
                (Some(_), None) => false,
            };
            if !fits {
                return Err(refusal);
            }
        }
        for (required, value, refusal) in [
            (self.grid_cols, measured.grid_cols, GridColumns),
            (self.grid_rows, measured.grid_rows, GridRows),
        ] {
            if value == Some(0) || required.is_some_and(|count| value != Some(count)) {
                return Err(refusal);
            }
        }
        Ok(())
    }

    /// Compare independently identified MIME and measured sizes to this slot.
    ///
    /// This is a post-measurement check, not validation of untrusted media
    /// bytes or a limit on a decoder's own memory use.
    ///
    /// # Errors
    /// Returns the first mismatch in MIME, encoded bytes, decoded bytes order.
    pub fn check_media_budget(
        &self,
        mime: &str,
        encoded_bytes: u64,
        decoded_bytes: u64,
    ) -> Result<(), AssetMediaRefusal> {
        if !self
            .mime_allow
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(mime))
        {
            return Err(AssetMediaRefusal::Mime);
        }
        if encoded_bytes > self.max_encoded_bytes {
            return Err(AssetMediaRefusal::EncodedBytes);
        }
        if decoded_bytes > self.max_decoded_bytes {
            return Err(AssetMediaRefusal::DecodedBytes);
        }
        Ok(())
    }
}

impl Assets {
    /// Look up a declared one-hop fallback in parsed asset declarations.
    /// This does not load the candidate or verify it fits a host budget.
    #[must_use]
    pub fn fallback_for(&self, primary: &str) -> Option<&AssetSlot> {
        let fallback = self.fallbacks.get(primary)?;
        self.slots.iter().find(|slot| &slot.id == fallback)
    }

    fn validate(&self) -> Result<()> {
        let reference = self.default_pack.strip_prefix("id://blob/blake3:");
        let valid_reference = reference.is_some_and(|reference| {
            let (digest, label) = reference
                .split_once('#')
                .map_or((reference, None), |(digest, label)| (digest, Some(label)));
            digest.len() == 64
                && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
                && label.is_none_or(|label| {
                    !label.is_empty()
                        && !label
                            .chars()
                            .any(|ch| ch.is_whitespace() || ch.is_control() || ch == '#')
                })
        });
        ensure!(
            valid_reference,
            "assets.default_pack must be a full BLAKE3 blob reference"
        );
        ensure!(!self.slots.is_empty(), "assets.slots must not be empty");
        let mut ids = std::collections::HashSet::new();
        for slot in &self.slots {
            ensure!(
                !slot.id.is_empty()
                    && slot
                        .id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
                "assets.slots.id must be a nonempty ASCII identifier"
            );
            ensure!(
                ids.insert(&slot.id),
                "duplicate assets.slots.id {:?}",
                slot.id
            );
            ensure!(
                !slot.mime_allow.is_empty(),
                "asset slot {:?} needs mime_allow",
                slot.id
            );
            ensure_distinct_entries(&slot.mime_allow, "assets.slots.mime_allow")?;
            for mime in &slot.mime_allow {
                let valid = mime.split_once('/').is_some_and(|(kind, subtype)| {
                    !kind.is_empty()
                        && !subtype.is_empty()
                        && kind
                            .bytes()
                            .chain(subtype.bytes())
                            .all(|b| b.is_ascii_alphanumeric() || b"!#$&^_.+-".contains(&b))
                });
                ensure!(valid, "invalid assets.slots.mime_allow entry {mime:?}");
            }
            ensure!(
                slot.max_encoded_bytes > 0 && slot.max_decoded_bytes > 0,
                "asset slot {:?} byte ceilings must be positive",
                slot.id
            );
            if let Some(minimum) = slot.min_alpha_coverage_bps {
                ensure!(
                    minimum <= FULL_ALPHA_COVERAGE_BPS
                        && matches!(
                            slot.kind,
                            AssetKind::SpriteSheet
                                | AssetKind::TilesetGrid
                                | AssetKind::SingleImage
                        ),
                    "asset slot {:?} alpha coverage must be 0..=10000 basis points and image-only",
                    slot.id
                );
            }
            for dimension in [
                &slot.tile_width,
                &slot.tile_height,
                &slot.frame_width,
                &slot.frame_height,
            ]
            .into_iter()
            .flatten()
            {
                ensure!(
                    dimension.is_valid(),
                    "asset slot {:?} dimension must be positive and ordered",
                    slot.id
                );
            }
            ensure!(
                matches!(
                    (slot.grid_cols, slot.grid_rows),
                    (None, None) | (Some(1..), Some(1..))
                ),
                "asset slot {:?} grid_cols/grid_rows must be paired and positive",
                slot.id
            );
        }
        let slots: HashMap<_, _> = self
            .slots
            .iter()
            .map(|slot| (slot.id.as_str(), slot))
            .collect();
        for (primary, alternate) in &self.fallbacks {
            let declared_primary = slots.get(primary.as_str()).with_context(|| {
                format!("assets.fallbacks names unknown primary slot {primary:?}")
            })?;
            let declared_alternate = slots.get(alternate.as_str()).with_context(|| {
                format!("assets.fallbacks names unknown fallback slot {alternate:?}")
            })?;
            ensure!(
                primary != alternate,
                "asset fallback cannot refer to itself"
            );
            ensure!(
                !self.fallbacks.contains_key(alternate),
                "asset fallback chains are not allowed"
            );
            ensure!(
                declared_primary.kind == declared_alternate.kind
                    && declared_primary.visibility == declared_alternate.visibility,
                "asset fallback must have the same kind and visibility as its primary"
            );
        }
        Ok(())
    }
}

/// Bridge declaration (`[bridge]` in `app.toml`, #18845): the namespace
/// bridged messages land in, the kinds the bridge files, its quota, the
/// channels it reads from and posts to, and how long captures are kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bridge {
    /// The namespace bridged objects land in.
    pub namespace: String,
    /// The object and link kinds the bridge files.
    pub kinds: Vec<String>,
    /// Most creations the bridge asks for under one grant.
    pub quota: u64,
    /// The channels the bridge reads from and posts to.
    pub channels: Vec<String>,
    /// How long a capture is kept, in seconds.
    pub capture_ttl_seconds: u64,
}

/// Curator declaration (`[curator]` in `app.toml`, #18845): the one
/// namespace a curator files into, the kinds it files, and its quota.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Curator {
    /// The namespace filed objects land in.
    pub namespace: String,
    /// The object and link kinds the app files.
    pub kinds: Vec<String>,
    /// Most creations the app asks for under one grant.
    pub quota: u64,
}

/// Accessibility declaration (`[accessibility]` in `app.toml`, #18854).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Accessibility {
    /// Input modalities the app requires (e.g. `keypad`, `pointer`).
    #[serde(default)]
    pub input_modalities: Vec<String>,
    /// How time pressure works in the app (e.g. `blocking-wait`, `none`).
    #[serde(default)]
    pub timing_pressure: Option<String>,
    /// Whether information is carried by colour (`none`, …).
    #[serde(default)]
    pub colour_dependence: Option<String>,
    /// Availability of text alternatives for non-text content (`full`, …).
    #[serde(default)]
    pub text_alternatives: Option<String>,
}

/// Multi-platform support declaration (`[platforms]` in `app.toml`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Platforms {
    /// Supported platform IDs (e.g. `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).
    #[serde(default)]
    pub supported: Vec<String>,
    /// Preferred surface kind (`screen`, `semantic`, `text`).
    #[serde(default)]
    pub default_surface: Option<String>,
    /// Whether the app supports newline-delimited `roc-stdio` line mode.
    #[serde(default)]
    pub line_mode: bool,
    /// Optional relative path to the standalone `roc-web-wasm` bundle.
    #[serde(default)]
    pub wasm_bundle: Option<PathBuf>,
    /// Declared purity class (`pure` or `impure`).
    #[serde(default)]
    pub purity: Option<String>,
    /// Explicit permission / capability names declared for this app.
    #[serde(default)]
    pub permissions: Vec<String>,
    /// Optional transport suitability (`[platforms.transport]`, #21549):
    /// how quickly the app needs updates and which carriers suit it.
    #[serde(default)]
    pub transport: Option<id_caps::transport_suitability::TransportSuitability>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Optional declared purity class (`pure` or `impure`).
    #[serde(default)]
    pub purity: Option<String>,
    /// Optional default composition mode (`embed` or `integrate`).
    #[serde(default)]
    pub default_composition_mode: Option<String>,
    /// Optional primary genre slug (1..=32 ASCII bytes, lowercase kebab-case).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_genre: Option<String>,
    /// Optional ordered list of unique genre slugs (max 8; first matches `primary_genre` when both are set).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    /// Optional ordered list of taxonomy topic slugs (PR #32230).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub topics: Vec<String>,
    /// Optional ordered list of taxonomy tag slugs (PR #32230).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Program {
    pub kind: String,
    #[serde(default)]
    pub source: Option<PathBuf>,
    #[serde(default)]
    pub module_hash: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interfaces {
    #[serde(default)]
    pub cli: Option<CliInterface>,
    #[serde(default)]
    pub web: Option<WebInterface>,
    /// Input events the app opts into, separately for each producer
    /// environment. Missing input declarations preserve keyboard-only apps.
    #[serde(default)]
    pub input: Option<InputInterfaces>,
}

/// Per-environment input event allowlists from the input-event-model design.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputInterfaces {
    #[serde(default)]
    pub native: Vec<String>,
    #[serde(default)]
    pub web: Vec<String>,
    #[serde(default)]
    pub tui: Vec<String>,
    #[serde(default)]
    pub android: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CliInterface {
    pub commands: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WebInterface {
    pub mode: String,
    pub route: String,
    #[serde(default)]
    pub socket: Option<String>,
    /// `app` opts this app's own surface into taking over the browser menu.
    #[serde(default)]
    pub context_menu: Option<String>,
    /// Client-side presentation assets the web surface serves from the app
    /// folder (#10392 §4.6), the HTML pages first.
    #[serde(default)]
    pub assets: Vec<String>,
    /// How the app's pages reach the client: `multi` (default) or `single`.
    #[serde(default)]
    pub pages: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capabilities {
    #[serde(default)]
    pub request: Vec<String>,
    /// Optional bounded capability-requirements expression (`[capabilities.expr]`
    /// or `[capabilities.requirements]`, `IDEA-0446` / `IDEA-0536`).
    #[serde(
        default,
        alias = "requirements",
        skip_serializing_if = "Option::is_none"
    )]
    pub expr: Option<CapRequirementsToml>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resources {
    #[serde(default)]
    pub files: Vec<String>,
}

/// A manifest accepted by discovery, paired with its containing directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredApp {
    pub path: PathBuf,
    pub manifest: AppManifest,
}

/// Results of scanning an apps root. A malformed app is reported without
/// preventing other app folders from being discovered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppDiscovery {
    pub apps: Vec<DiscoveredApp>,
    pub errors: Vec<String>,
}

/// Changes in accepted manifest metadata across one explicit reload.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppCatalogDelta {
    /// Newly discovered app IDs, sorted.
    pub added: Vec<String>,
    /// Previously accepted app IDs no longer discovered, sorted.
    pub removed: Vec<String>,
    /// Existing IDs with changed accepted manifests or paths, sorted.
    pub changed: Vec<String>,
    /// Whether the catalog's discovery errors changed.
    pub errors_changed: bool,
}

/// An in-memory app catalog that can refresh discovery without rebuilding
/// the host process. Each reload replaces the full snapshot, including
/// per-app errors, with the result of scanning the catalog's root again.
#[derive(Clone, Debug)]
pub struct AppCatalog {
    root: PathBuf,
    discovery: AppDiscovery,
}

impl AppCatalog {
    /// Scan `root` and retain it as the source for later explicit reloads.
    pub fn load(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref().to_path_buf();
        let discovery = discover_apps(&root);
        Self { root, discovery }
    }

    /// Return the latest complete discovery snapshot.
    #[must_use]
    pub fn snapshot(&self) -> &AppDiscovery {
        &self.discovery
    }

    /// Replace the current snapshot with a fresh scan of the same root.
    pub fn reload(&mut self) -> &AppDiscovery {
        self.discovery = discover_apps(&self.root);
        &self.discovery
    }

    /// Refresh discovery and return a stable difference from the prior snapshot.
    /// This compares accepted manifests and paths; it does not hash program
    /// bytes, watch the filesystem, or update a running service's routes.
    pub fn reload_with_delta(&mut self) -> AppCatalogDelta {
        fn by_id(discovery: &AppDiscovery) -> std::collections::BTreeMap<&str, &DiscoveredApp> {
            discovery
                .apps
                .iter()
                .map(|app| (app.manifest.app.id.as_str(), app))
                .collect()
        }

        let refreshed = discover_apps(&self.root);
        let previous = by_id(&self.discovery);
        let next = by_id(&refreshed);
        let mut delta = AppCatalogDelta {
            errors_changed: self.discovery.errors != refreshed.errors,
            ..AppCatalogDelta::default()
        };
        for (&id, app) in &next {
            match previous.get(id) {
                None => delta.added.push(id.to_owned()),
                Some(old) if old != app => delta.changed.push(id.to_owned()),
                Some(_) => {}
            }
        }
        for &id in previous.keys() {
            if !next.contains_key(id) {
                delta.removed.push(id.to_owned());
            }
        }
        self.discovery = refreshed;
        delta
    }
}

/// Parse and validate a manifest against its containing folder name.
pub fn parse_app_manifest(source: &str, folder_name: &str) -> Result<AppManifest> {
    let manifest: AppManifest = toml::from_str(source).context("parse app.toml")?;
    if let Some(assets) = &manifest.assets {
        assets.validate()?;
        for slot in &assets.slots {
            if let Some(performance) = &slot.performance {
                performance.validate()?;
            }
        }
    }
    if let Some(performance) = &manifest.performance {
        performance.validate()?;
    }
    ensure!(
        is_kebab_id(&manifest.app.id),
        "app.id must be a kebab-case identifier"
    );
    ensure!(
        manifest.app.id == folder_name,
        "app.id {:?} does not match folder name {:?}",
        manifest.app.id,
        folder_name
    );
    ensure!(
        !manifest.app.name.trim().is_empty(),
        "app.name must not be empty"
    );
    ensure!(
        !manifest.app.version.trim().is_empty(),
        "app.version must not be empty"
    );
    // A native Roc world is already hosted by the world runner. It does not
    // need a synthetic web route or CLI command in order to be discoverable.
    let world_only = manifest
        .program
        .as_ref()
        .is_some_and(|program| program.kind == "roc-world")
        && manifest.platforms.as_ref().is_some_and(|platforms| {
            platforms.supported.len() == 1
                && platforms.supported[0] == "roc-world"
                && platforms.wasm_bundle.is_none()
        });
    ensure!(
        world_only || manifest.interfaces.cli.is_some() || manifest.interfaces.web.is_some(),
        "at least one [interfaces.cli] or [interfaces.web] section is required"
    );
    if let Some(cli) = &manifest.interfaces.cli {
        ensure!(
            !cli.commands.is_empty(),
            "interfaces.cli.commands must list at least one command"
        );
        ensure_distinct_entries(&cli.commands, "interfaces.cli.commands")?;
    }
    if let Some(input) = &manifest.interfaces.input {
        for (environment, events) in [
            ("native", input.native.as_slice()),
            ("web", input.web.as_slice()),
            ("tui", input.tui.as_slice()),
            ("android", input.android.as_slice()),
        ] {
            let field = format!("interfaces.input.{environment}");
            ensure_distinct_entries(events, &field)?;
            for event in events {
                if environment == "web"
                    && event == "secondary_press"
                    && manifest
                        .interfaces
                        .web
                        .as_ref()
                        .and_then(|web| web.context_menu.as_deref())
                        == Some("app")
                {
                    continue;
                }
                if let Some(reason) = input_refusal(environment, event) {
                    anyhow::bail!("{field} refuses event {event:?}: {reason}");
                }
            }
        }
    }
    if let Some(capabilities) = &manifest.capabilities {
        ensure_distinct_entries(&capabilities.request, "capabilities.request")?;
    }
    if let Some(resources) = &manifest.resources {
        ensure_distinct_entries(&resources.files, "resources.files")?;
        for entry in &resources.files {
            ensure!(
                is_confined_relative_path(entry),
                "resources.files entry {entry:?} must be a relative path inside the app folder"
            );
        }
    }
    if let Some(program) = &manifest.program {
        ensure!(
            !program.kind.trim().is_empty(),
            "program.kind must not be empty"
        );
        ensure!(
            program.source.is_some() ^ program.module_hash.is_some(),
            "[program] must set exactly one of source or module_hash"
        );
        if let Some(source) = &program.source {
            ensure!(
                !source.as_os_str().is_empty()
                    && source
                        .components()
                        .all(|part| matches!(part, Component::Normal(_))),
                "program.source must be a non-empty relative path inside the app folder"
            );
        }
        if let Some(hash) = &program.module_hash {
            // Same shape as the world-apply manifest's module_hash
            // (world_manifest.rs): 1 to 64 plain hex digits.
            let valid = !hash.is_empty()
                && hash.len() <= 64
                && hash.bytes().all(|byte| byte.is_ascii_hexdigit());
            ensure!(valid, "program.module_hash must be 1 to 64 hex digits");
        }
    }
    if let Some(web) = &manifest.interfaces.web {
        ensure!(
            matches!(web.mode.as_str(), "adapter" | "direct"),
            "interfaces.web.mode must be adapter or direct"
        );
        ensure!(
            web.context_menu
                .as_deref()
                .map_or(true, |mode| mode == "app"),
            "interfaces.web.context_menu must be app when present"
        );
        ensure!(
            web.pages
                .as_deref()
                .is_none_or(|pages| matches!(pages, "multi" | "single")),
            "interfaces.web.pages must be multi or single when present"
        );
        ensure_distinct_entries(&web.assets, "interfaces.web.assets")?;
        for entry in &web.assets {
            ensure!(
                is_confined_relative_path(entry),
                "interfaces.web.assets entry {entry:?} must be a relative path inside the app folder"
            );
        }
        ensure!(
            is_safe_web_path(&web.route),
            "interfaces.web.route must be an absolute path without traversal, empty or dot segments, whitespace, ? or #"
        );
        if let Some(socket) = &web.socket {
            ensure!(
                is_safe_web_path(socket),
                "interfaces.web.socket must be an absolute path without traversal, empty or dot segments, whitespace, ? or #"
            );
            // One namespace at the binding layer (#6454): a section whose
            // route and socket name the same path can never bind, so parse
            // rejects it with the binding layer's own rule wording.
            ensure!(
                socket != &web.route,
                "[interfaces.web] route and socket both bind {:?}; they must differ",
                web.route
            );
        }
    }
    if let Some(platforms) = &manifest.platforms {
        ensure_distinct_entries(&platforms.supported, "platforms.supported")?;
        for platform in &platforms.supported {
            ensure!(
                matches!(
                    platform.as_str(),
                    "roc-world"
                        | "roc-stdio"
                        | "roc-web-wasm"
                        | "roc-html"
                        | "roc-gopher"
                        | "roc-gemini"
                        | "roc-telnet"
                        | "roc-ssh"
                ),
                "unknown platform {platform:?} in [platforms].supported"
            );
        }
        if let Some(surface) = &platforms.default_surface {
            ensure!(
                matches!(surface.as_str(), "screen" | "semantic" | "text"),
                "platforms.default_surface must be screen, semantic, or text"
            );
        }
        if let Some(purity) = &platforms.purity {
            ensure!(
                matches!(purity.as_str(), "pure" | "impure"),
                "platforms.purity must be pure or impure"
            );
        }
        if let Some(bundle) = &platforms.wasm_bundle {
            ensure!(
                !bundle.as_os_str().is_empty()
                    && bundle
                        .components()
                        .all(|part| matches!(part, Component::Normal(_))),
                "platforms.wasm_bundle must be a non-empty relative path inside the app folder"
            );
        }
        ensure_distinct_entries(&platforms.permissions, "platforms.permissions")?;
        if let Some(transport) = &platforms.transport {
            transport.validate()?;
        }
    }
    if let Some(purity) = &manifest.app.purity {
        ensure!(
            matches!(purity.as_str(), "pure" | "impure"),
            "app.purity must be pure or impure"
        );
    }
    if let Some(mode) = &manifest.app.default_composition_mode {
        ensure!(
            matches!(mode.as_str(), "embed" | "integrate"),
            "app.default_composition_mode must be embed or integrate"
        );
    }
    validate_app_genres(&manifest.app)?;

    let parsed_expr_doc = if let Some(expr_toml) = manifest
        .capabilities
        .as_ref()
        .and_then(|caps| caps.expr.as_ref())
    {
        let doc = expr_toml
            .to_requirements_doc()
            .context("invalid [capabilities.expr]")?;
        validate_cap_expr_registry(&doc, &PROVIDER_REGISTRY)?;
        Some(doc)
    } else {
        None
    };

    if let Some(spec) = &manifest.specializations {
        let supported_set: Option<BTreeSet<String>> = manifest
            .platforms
            .as_ref()
            .filter(|platforms| !platforms.supported.is_empty())
            .map(|platforms| platforms.supported.iter().cloned().collect());
        validate_specializations(spec, supported_set.as_ref(), &PROVIDER_REGISTRY)
            .context("invalid [specializations]")?;
    }

    if let Some(purity) = &manifest.purity {
        if let Some(max_env) = purity.max_envelope_level {
            ensure!(
                max_env >= purity.level,
                "[purity].max_envelope_level ({}) cannot be lower than [purity].level ({})",
                max_env.wire_name(),
                purity.level.wire_name()
            );
        }
        if let Some(legacy_plat_purity) = manifest
            .platforms
            .as_ref()
            .and_then(|platforms| platforms.purity.as_deref())
        {
            validate_legacy_purity_consistency(
                "platforms.purity",
                legacy_plat_purity,
                purity.level,
            )?;
        }
        if let Some(legacy_app_purity) = manifest.app.purity.as_deref() {
            validate_legacy_purity_consistency("app.purity", legacy_app_purity, purity.level)?;
        }
        if let (Some(decl_mode), Some(legacy_mode)) = (
            purity.composition_mode,
            manifest.app.default_composition_mode.as_deref(),
        ) {
            let expected_legacy = match decl_mode {
                CompositionMode::Embed => "embed",
                CompositionMode::Integrate => "integrate",
            };
            ensure!(
                legacy_mode == expected_legacy,
                "[purity].composition_mode ({expected_legacy}) contradicts app.default_composition_mode ({legacy_mode})"
            );
        }
        if let Some(doc) = &parsed_expr_doc {
            let min_req = min_required_purity(&doc.required, &PROVIDER_REGISTRY);
            ensure!(
                min_req <= purity.level,
                "[capabilities.expr] requires at least purity `{}` which exceeds declared [purity].level `{}`",
                min_req.wire_name(),
                purity.level.wire_name()
            );
        }
    } else if let Some(doc) = &parsed_expr_doc {
        let declares_pure = manifest.app.purity.as_deref() == Some("pure")
            || manifest
                .platforms
                .as_ref()
                .and_then(|platforms| platforms.purity.as_deref())
                == Some("pure");
        if declares_pure {
            let min_req = min_required_purity(&doc.required, &PROVIDER_REGISTRY);
            ensure!(
                min_req == PurityLevel::L1Pure,
                "[capabilities.expr] requires purity `{}` which contradicts declared `pure` posture",
                min_req.wire_name()
            );
        }
    }

    Ok(manifest)
}

fn validate_cap_expr_registry(doc: &CapRequirementsDoc, registry: &ProviderRegistry) -> Result<()> {
    for cap in collect_referenced_caps(&doc.required) {
        ensure_registered_expr_cap(&cap, "capabilities.expr.required", registry)?;
    }
    for clause in &doc.optional {
        for cap in collect_referenced_caps(&clause.expr) {
            ensure_registered_expr_cap(&cap, "capabilities.expr.optional", registry)?;
        }
    }
    Ok(())
}

fn ensure_registered_expr_cap(cap: &str, context: &str, registry: &ProviderRegistry) -> Result<()> {
    ensure!(
        cap != "*" && cap != UNKNOWN_CAP_USAGE_KEY && cap != "RegistryProbe",
        "{context} forbids wildcard, unknown, or test-probe capability {cap:?}"
    );
    ensure!(
        registry.get(cap).is_some(),
        "{context} references unregistered capability {cap:?}"
    );
    Ok(())
}

fn validate_legacy_purity_consistency(field: &str, legacy: &str, level: PurityLevel) -> Result<()> {
    match legacy {
        "pure" => ensure!(
            level == PurityLevel::L1Pure,
            "{field} = \"pure\" contradicts [purity].level = \"{}\"",
            level.wire_name()
        ),
        "impure" => ensure!(
            level != PurityLevel::L1Pure,
            "{field} = \"impure\" contradicts [purity].level = \"pure\""
        ),
        _ => {}
    }
    Ok(())
}

fn min_required_purity(expr: &CapExpr, registry: &ProviderRegistry) -> PurityLevel {
    match expr {
        CapExpr::Atom { cap, .. } => registry.min_purity_level_for_name(cap),
        CapExpr::AllOf(items) => items.iter().fold(PurityLevel::L1Pure, |acc, item| {
            acc.join(min_required_purity(item, registry))
        }),
        CapExpr::AnyOf(items) | CapExpr::Prefer(items) => items
            .iter()
            .map(|item| min_required_purity(item, registry))
            .min()
            .unwrap_or(PurityLevel::UnscopedImpure),
    }
}

impl AppManifest {
    /// Resolve this app's declarative [`CapRequirementsDoc`] from
    /// `[capabilities.expr]` when present, or synthesize a deterministic
    /// fallback from registered `[platforms].permissions` / `[capabilities].request`.
    pub fn capability_requirements_doc(&self) -> Result<CapRequirementsDoc> {
        if let Some(expr) = self
            .capabilities
            .as_ref()
            .and_then(|caps| caps.expr.as_ref())
        {
            return expr
                .to_requirements_doc()
                .context("invalid [capabilities.expr]");
        }
        let mut caps = BTreeSet::new();
        if let Some(platforms) = &self.platforms {
            for name in &platforms.permissions {
                if PROVIDER_REGISTRY.get(name).is_some() {
                    caps.insert(name.clone());
                }
            }
        }
        if let Some(capabilities) = &self.capabilities {
            for name in &capabilities.request {
                if PROVIDER_REGISTRY.get(name).is_some() {
                    caps.insert(name.clone());
                }
            }
        }
        let items = caps.into_iter().map(CapExpr::atom).collect();
        Ok(CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(items),
            optional: Vec::new(),
        })
    }

    /// Resolve this app's upper-bound Track G [`PurityLevel`].
    #[must_use]
    pub fn resolved_purity_level(&self) -> PurityLevel {
        if let Some(purity) = &self.purity {
            return purity.level;
        }
        if let Ok(doc) = self.capability_requirements_doc() {
            let derived = min_required_purity(&doc.required, &PROVIDER_REGISTRY);
            if derived != PurityLevel::L1Pure {
                return derived;
            }
        }
        let legacy = self
            .platforms
            .as_ref()
            .and_then(|platforms| platforms.purity.as_deref())
            .or(self.app.purity.as_deref());
        if legacy == Some("impure") {
            PurityLevel::UnscopedImpure
        } else {
            PurityLevel::L1Pure
        }
    }

    /// Build a canonical, content-addressed [`WorldPreflightManifest`] from
    /// this validated [`AppManifest`] (`IDEA-0536` / `IDEA-0579`).
    pub fn to_preflight_manifest(
        &self,
        release_digest: impl Into<String>,
        host_ceiling: Option<&CapOfferSet>,
        storage_scope: Option<StorageScopePolicy>,
    ) -> Result<WorldPreflightManifest> {
        let doc = self.capability_requirements_doc()?;
        let supported_platforms = self
            .platforms
            .as_ref()
            .map(|platforms| platforms.supported.clone())
            .unwrap_or_default();
        let default_ceiling = if let Some(ceiling) = host_ceiling {
            ceiling.clone()
        } else {
            let mut names = PROVIDER_REGISTRY.default_ceiling_names();
            names.extend(collect_referenced_caps(&doc.required));
            for opt in &doc.optional {
                names.extend(collect_referenced_caps(&opt.expr));
            }
            names.retain(|cap| {
                cap != "*"
                    && cap != UNKNOWN_CAP_USAGE_KEY
                    && cap != "RegistryProbe"
                    && PROVIDER_REGISTRY.get(cap).is_some()
            });
            CapOfferSet::from_owned_names(names)
        };
        let manifest = WorldPreflightManifest::build(
            self.app.id.clone(),
            release_digest,
            self.resolved_purity_level(),
            supported_platforms,
            &doc,
            &default_ceiling,
            self.specializations.clone(),
            Vec::new(),
            storage_scope,
            &PROVIDER_REGISTRY,
        )
        .context("build preflight manifest from app.toml")?;
        Ok(manifest)
    }
}

/// Return the design's explicit refusal reason when an event is not
/// producible in an environment. `None` means the environment supports it.
fn input_refusal(environment: &str, event: &str) -> Option<&'static str> {
    let supported = match (environment, event) {
        (_, "press" | "release" | "cancel" | "drag" | "scroll") => true,
        ("native" | "web" | "android", "long_press") => true,
        ("tui", "long_press") => return Some("no_timing_source"),
        ("native" | "web" | "tui", "hover_enter" | "hover_leave" | "hover_move") => true,
        ("android", "hover_enter" | "hover_leave" | "hover_move") => {
            return Some("hover_unsupported");
        }
        ("native" | "tui", "secondary_press") => true,
        ("web", "secondary_press") => return Some("context_menu_not_claimed"),
        ("android", "secondary_press") => return Some("no_secondary_button"),
        (_, "drag_move") => true,
        (_, "pinch") => return Some("gesture_not_in_subset"),
        (_, "multi_touch") => return Some("multi_touch_deferred"),
        _ => return Some("unknown_or_unsupported_event"),
    };
    if supported { None } else { Some("unsupported") }
}

#[derive(Default)]
struct WebBindingIndex {
    route_owners: HashMap<String, usize>,
    socket_owners: HashMap<String, usize>,
    #[cfg(test)]
    lookups: Cell<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WebBindingConflict<'a> {
    DuplicateRoute { owner_index: usize },
    RouteWithSocket { owner_index: usize },
    DuplicateSocket { owner_index: usize, socket: &'a str },
    SocketWithRoute { owner_index: usize, socket: &'a str },
}

impl WebBindingConflict<'_> {
    fn owner_index(self) -> usize {
        match self {
            Self::DuplicateRoute { owner_index }
            | Self::RouteWithSocket { owner_index }
            | Self::DuplicateSocket { owner_index, .. }
            | Self::SocketWithRoute { owner_index, .. } => owner_index,
        }
    }

    fn diagnostic(
        self,
        manifest_path: &Path,
        app_id: &str,
        web: &WebInterface,
        owner_id: &str,
    ) -> String {
        match self {
            Self::DuplicateRoute { .. } => format!(
                "{}: app {:?} duplicates interfaces.web.route {:?} already registered by app {:?}; app not registered",
                manifest_path.display(),
                app_id,
                web.route,
                owner_id
            ),
            Self::RouteWithSocket { .. } => format!(
                "{}: app {:?} route {:?} (interfaces.web.route) collides with interfaces.web.socket already registered by app {:?}; app not registered",
                manifest_path.display(),
                app_id,
                web.route,
                owner_id
            ),
            Self::DuplicateSocket { socket, .. } => format!(
                "{}: app {:?} duplicates interfaces.web.socket {:?} already registered by app {:?}; app not registered",
                manifest_path.display(),
                app_id,
                socket,
                owner_id
            ),
            Self::SocketWithRoute { socket, .. } => format!(
                "{}: app {:?} socket {:?} (interfaces.web.socket) collides with interfaces.web.route already registered by app {:?}; app not registered",
                manifest_path.display(),
                app_id,
                socket,
                owner_id
            ),
        }
    }
}

impl WebBindingIndex {
    fn route_owner(&self, route: &str) -> Option<usize> {
        #[cfg(test)]
        self.lookups.set(self.lookups.get() + 1);
        self.route_owners.get(route).copied()
    }

    fn socket_owner(&self, socket: &str) -> Option<usize> {
        #[cfg(test)]
        self.lookups.set(self.lookups.get() + 1);
        self.socket_owners.get(socket).copied()
    }

    fn first_conflict<'a>(&self, web: &'a WebInterface) -> Option<WebBindingConflict<'a>> {
        if let Some(owner_index) = self.route_owner(&web.route) {
            return Some(WebBindingConflict::DuplicateRoute { owner_index });
        }
        if let Some(owner_index) = self.socket_owner(&web.route) {
            return Some(WebBindingConflict::RouteWithSocket { owner_index });
        }
        if let Some(socket) = web.socket.as_deref() {
            if let Some(owner_index) = self.socket_owner(socket) {
                return Some(WebBindingConflict::DuplicateSocket {
                    owner_index,
                    socket,
                });
            }
            if let Some(owner_index) = self.route_owner(socket) {
                return Some(WebBindingConflict::SocketWithRoute {
                    owner_index,
                    socket,
                });
            }
        }
        None
    }

    fn register(&mut self, web: &WebInterface, owner_index: usize) {
        self.route_owners.insert(web.route.clone(), owner_index);
        if let Some(socket) = &web.socket {
            self.socket_owners.insert(socket.clone(), owner_index);
        }
    }

    #[cfg(test)]
    fn lookup_count(&self) -> usize {
        self.lookups.get()
    }
}

/// The run manifests (#10392 §4.5, #14226) of discovered apps, keyed by app id.
///
/// The web surface's run loader reads them. An app's `capabilities.request`
/// becomes its required capabilities: the manifest declares no optional
/// ones, so the loader never starts an app without every capability it
/// asks for. `interfaces.web.assets` and `pages` become the presentation
/// assets (#14228) served from the app folder.
#[cfg(feature = "web")]
#[must_use]
pub fn run_apps(apps: &[DiscoveredApp]) -> id_web::RunApps {
    std::sync::Arc::new(
        apps.iter()
            .map(|app| {
                let manifest = &app.manifest;
                let run = id_web::RunManifest {
                    app: manifest.app.id.clone(),
                    version: manifest.app.version.clone(),
                    client_side: manifest
                        .interfaces
                        .web
                        .as_ref()
                        .map(|web| web.assets.clone())
                        .unwrap_or_default(),
                    capabilities: id_web::runs::ManifestCapabilities {
                        required: manifest
                            .capabilities
                            .as_ref()
                            .map(|caps| caps.request.clone())
                            .unwrap_or_default(),
                        optional: Vec::new(),
                    },
                    pages: match manifest
                        .interfaces
                        .web
                        .as_ref()
                        .and_then(|web| web.pages.as_deref())
                    {
                        Some("single") => id_web::presentation::Pages::Single,
                        _ => id_web::presentation::Pages::Multi,
                    },
                    transport: manifest
                        .platforms
                        .as_ref()
                        .and_then(|platforms| platforms.transport.clone()),
                    root: Some(app.path.clone()),
                };
                (manifest.app.id.clone(), run)
            })
            .collect(),
    )
}

/// Scan immediate child folders for `app.toml`, isolating errors to each app.
pub fn discover_apps(root: impl AsRef<Path>) -> AppDiscovery {
    let root = root.as_ref();
    let mut discovery = AppDiscovery::default();
    // The canonicalized root is the containment boundary for the
    // resolve-and-contain symlink rule documented at the top of this
    // module. A root that cannot be canonicalized is reported exactly
    // like a root that cannot be read.
    let canonical_root = match fs::canonicalize(root) {
        Ok(path) => path,
        Err(error) => {
            discovery
                .errors
                .push(format!("{}: {error}", root.display()));
            return discovery;
        }
    };
    let mut web_bindings = WebBindingIndex::default();
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) => {
            discovery
                .errors
                .push(format!("{}: {error}", root.display()));
            return discovery;
        }
    };

    let mut folders = entries
        .filter_map(|entry| match entry {
            Ok(entry) => Some(entry.path()),
            Err(error) => {
                discovery
                    .errors
                    .push(format!("{}: {error}", root.display()));
                None
            }
        })
        .filter(|path| path.is_dir())
        .collect::<Vec<_>>();
    folders.sort();

    for folder in folders {
        let manifest_path = folder.join("app.toml");
        if !manifest_path.is_file() {
            continue;
        }
        // Resolve and contain: the candidate folder itself must resolve
        // to a path inside the canonicalized apps root. A resolution
        // failure or an outside resolution is a named per-app error and
        // the folder is not registered.
        let resolved = match fs::canonicalize(&folder) {
            Ok(path) => path,
            Err(error) => {
                discovery.errors.push(format!(
                    "{}: cannot resolve app folder {}: {error}",
                    folder.display(),
                    folder.display()
                ));
                continue;
            }
        };
        if !resolved.starts_with(&canonical_root) {
            discovery.errors.push(format!(
                "{}: app folder resolves to {} outside the apps root {} - symlinked app folders must resolve inside the apps root",
                folder.display(),
                resolved.display(),
                canonical_root.display()
            ));
            continue;
        }
        // Unlike program.source (existence-only here), discovery reads
        // app.toml itself. Resolve it against this app's boundary before
        // opening it; an in-root sibling is still outside this app.
        let resolved_manifest = match fs::canonicalize(&manifest_path) {
            Ok(path) => path,
            Err(error) => {
                discovery.errors.push(format!(
                    "{}: cannot resolve app manifest: {error}",
                    manifest_path.display()
                ));
                continue;
            }
        };
        if !resolved_manifest.starts_with(&resolved) {
            discovery.errors.push(format!(
                "{}: app manifest resolves to {} outside the app folder {}",
                manifest_path.display(),
                resolved_manifest.display(),
                resolved.display()
            ));
            continue;
        }
        let folder_name = folder
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let parsed = fs::read_to_string(&resolved_manifest)
            .with_context(|| format!("read {}", manifest_path.display()))
            .and_then(|source| parse_app_manifest(&source, folder_name));
        match parsed {
            Ok(manifest) => {
                if let Some(source) = manifest
                    .program
                    .as_ref()
                    .and_then(|program| program.source.as_ref())
                {
                    let source_path = folder.join(source);
                    if !source_path.exists() {
                        discovery.errors.push(format!(
                            "{}: program.source {} does not exist in app folder {}",
                            manifest_path.display(),
                            source.display(),
                            folder.display()
                        ));
                        continue;
                    }
                }
                if let Some(web) = manifest.interfaces.web.as_ref() {
                    if let Some(conflict) = web_bindings.first_conflict(web) {
                        let owner = &discovery.apps[conflict.owner_index()];
                        discovery.errors.push(conflict.diagnostic(
                            &manifest_path,
                            &manifest.app.id,
                            web,
                            &owner.manifest.app.id,
                        ));
                        continue;
                    }
                    web_bindings.register(web, discovery.apps.len());
                }
                discovery.apps.push(DiscoveredApp {
                    path: folder,
                    manifest,
                });
            }
            Err(error) => discovery
                .errors
                .push(format!("{}: {error:#}", manifest_path.display())),
        }
    }
    discovery
}

fn is_safe_web_path(path: &str) -> bool {
    path.starts_with('/')
        && !path.chars().any(char::is_whitespace)
        && !path.contains('?')
        && !path.contains('#')
        && !path.split('/').any(|segment| segment == "..")
        // Phase 4 edge spellings (#4203, disposition 3): no empty
        // segment, so `/` itself, a trailing slash, and doubled
        // separators are rejected, not just traversal segments.
        && !path.split('/').skip(1).any(|segment| segment.is_empty())
        // Dot segments (#5427): a `.` segment is the remaining RFC 3986
        // dot segment -- `/a/./b`, `/./a`, and `/a/.` pass the checks
        // above but normalize onto `/a/b`, `/a`, and `/a/`, so one
        // normalized path would pass as two distinct routes/sockets
        // past the exact-string uniqueness checks downstream.
        && !path.split('/').skip(1).any(|segment| segment == ".")
}

/// One consistent list-entry rule for manifest string lists
/// (`interfaces.cli.commands`, `capabilities.request`, `resources.files`):
/// every entry must be non-blank with no leading or trailing whitespace, and
/// no entry may repeat. Duplicate and blank comparisons use the trimmed form,
/// so a whitespace-padded entry can neither evade the duplicate gate nor be
/// stored verbatim — padded entries are rejected, not silently trimmed.
/// Rejections name the field: like the #4082 duplicate gate this extends, a
/// repeated or padded entry is an authoring mistake the gate should name
/// rather than silently absorb.
fn ensure_distinct_entries(entries: &[String], field: &str) -> Result<()> {
    let mut seen = std::collections::HashSet::new();
    for entry in entries {
        let trimmed = entry.trim();
        ensure!(
            !trimmed.is_empty(),
            "{field} must not contain empty entries"
        );
        ensure!(
            entry.as_str() == trimmed,
            "{field} must not contain entries with leading or trailing whitespace: {entry:?}"
        );
        ensure!(
            seen.insert(trimmed.to_owned()),
            "{field} must not contain duplicates"
        );
    }
    Ok(())
}

/// Folder confinement for `[resources].files` entries (#4059): the design
/// rule is that everything is relative to the app folder — no absolute
/// paths, no references outside the folder. The check mirrors the
/// `program.source` rule above: the entry must be non-empty and every
/// path component must be a plain name, so a root, `.` or `..` component
/// anywhere in the entry rejects it. Glob segments such as `**` are
/// ordinary components and stay legal (`assets/**`, `web/templates/**`).
fn is_confined_relative_path(entry: &str) -> bool {
    // Segment-level, not only component-level: `Path::components`
    // normalizes an internal `.` away (`a/./b` yields just `a`, `b`),
    // so the raw segments are checked as well. An empty segment rejects
    // doubled or trailing separators along with the empty entry itself.
    !entry.is_empty()
        && !Path::new(entry).is_absolute()
        && Path::new(entry)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        && entry
            .split('/')
            .all(|segment| !segment.is_empty() && segment != "." && segment != "..")
}

fn is_kebab_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !id.contains("--")
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

const MAX_GENRE_SLUG_LEN: usize = 32;
const MAX_APP_GENRES: usize = 8;

/// Genre slug rule: 1..=32 ASCII bytes matching `^[a-z0-9]+(?:-[a-z0-9]+)*$`.
fn is_valid_genre_slug(s: &str) -> bool {
    (1..=MAX_GENRE_SLUG_LEN).contains(&s.len()) && is_kebab_id(s)
}

fn validate_app_genres(app: &AppInfo) -> Result<()> {
    if let Some(ref pg) = app.primary_genre {
        ensure!(
            is_valid_genre_slug(pg),
            "app.primary_genre {pg:?} must be 1..=32 lowercase alphanumeric/hyphen ASCII bytes with no leading, trailing, or doubled hyphens"
        );
    }
    ensure!(
        app.genres.len() <= MAX_APP_GENRES,
        "app.genres must contain at most {MAX_APP_GENRES} entries (got {})",
        app.genres.len()
    );
    let mut seen = std::collections::HashSet::with_capacity(app.genres.len());
    for genre in &app.genres {
        ensure!(
            is_valid_genre_slug(genre),
            "app.genres entry {genre:?} must be 1..=32 lowercase alphanumeric/hyphen ASCII bytes with no leading, trailing, or doubled hyphens"
        );
        ensure!(
            seen.insert(genre.as_str()),
            "app.genres must not contain duplicate entry {genre:?}"
        );
    }
    if let Some(ref pg) = app.primary_genre
        && !app.genres.is_empty()
    {
        ensure!(
            app.genres[0] == *pg,
            "app.genres[0] ({:?}) must match app.primary_genre ({pg:?})",
            app.genres[0]
        );
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const MANIFEST: &str = r#"
[app]
id = "tic-tac-toe"
name = "Tic Tac Toe"
version = "0.1.0"

[program]
kind = "roc-world"
source = "program/"

[interfaces.web]
mode = "adapter"
route = "/tic-tac-toe"
"#;

    fn manifest_with_web(id: &str, route: &str, socket: Option<&str>) -> String {
        let socket = socket
            .map(|socket| format!("socket = {socket:?}\n"))
            .unwrap_or_default();
        format!(
            "[app]\nid = {id:?}\nname = {id:?}\nversion = \"0.1.0\"\n\n[program]\nkind = \"roc-world\"\nsource = \"program/\"\n\n[interfaces.web]\nmode = \"adapter\"\nroute = {route:?}\n{socket}"
        )
    }

    fn write_discoverable_app(root: &Path, folder: &str, manifest: &str) {
        let app = root.join(folder);
        fs::create_dir_all(app.join("program")).unwrap();
        fs::write(app.join("app.toml"), manifest).unwrap();
    }

    #[test]
    fn app_catalog_reload_delta_separates_additions_removals_and_manifest_edits() {
        let root = tempfile::tempdir().unwrap();
        let removed = CLI_MANIFEST.replace("tic-tac-toe", "retire");
        let changed = CLI_MANIFEST.replace("tic-tac-toe", "edit");
        write_discoverable_app(root.path(), "retire", &removed);
        write_discoverable_app(root.path(), "edit", &changed);
        let mut catalog = AppCatalog::load(root.path());

        fs::remove_file(root.path().join("retire/app.toml")).unwrap();
        fs::write(
            root.path().join("edit/app.toml"),
            changed.replace("Tic Tac Toe", "New title"),
        )
        .unwrap();
        for id in ["z-added", "a-added"] {
            write_discoverable_app(root.path(), id, &CLI_MANIFEST.replace("tic-tac-toe", id));
        }
        write_discoverable_app(root.path(), "invalid", &CLI_MANIFEST);
        assert_eq!(
            catalog.reload_with_delta(),
            AppCatalogDelta {
                added: vec!["a-added".to_owned(), "z-added".to_owned()],
                removed: vec!["retire".to_owned()],
                changed: vec!["edit".to_owned()],
                errors_changed: true,
            }
        );
        assert_eq!(catalog.snapshot().apps.len(), 3);
        assert_eq!(catalog.snapshot().errors.len(), 1);
        assert_eq!(catalog.reload_with_delta(), AppCatalogDelta::default());
    }

    #[test]
    fn app_catalog_reload_replaces_snapshot_deterministically_without_recreating_catalog() {
        // Oracle: design_id2028 §4.1 and acceptance criterion 2 require
        // an explicit reload to discover app changes deterministically while
        // isolating malformed apps. The same catalog instance models the host's
        // long-lived catalog; recreating it would only test startup discovery.
        let root = tempfile::tempdir().unwrap();
        write_discoverable_app(
            root.path(),
            "z-valid",
            &CLI_MANIFEST.replace("tic-tac-toe", "z-valid"),
        );
        let mut catalog = AppCatalog::load(root.path());
        assert_eq!(catalog.snapshot().apps.len(), 1);

        write_discoverable_app(
            root.path(),
            "a-valid",
            &CLI_MANIFEST.replace("tic-tac-toe", "a-valid"),
        );
        write_discoverable_app(
            root.path(),
            "m-invalid",
            &CLI_MANIFEST.replace("tic-tac-toe", "wrong-id"),
        );

        let refreshed = catalog.reload().clone();
        let repeated = catalog.reload().clone();

        assert_eq!(
            refreshed
                .apps
                .iter()
                .map(|app| app.manifest.app.id.as_str())
                .collect::<Vec<_>>(),
            ["a-valid", "z-valid"]
        );
        assert_eq!(refreshed.errors.len(), 1);
        assert_eq!(repeated, refreshed, "reloading unchanged files is stable");
    }

    #[test]
    fn parses_app_manifest_and_matches_folder() {
        let manifest = parse_app_manifest(MANIFEST, "tic-tac-toe").unwrap();
        assert_eq!(manifest.app.id, "tic-tac-toe");
        assert_eq!(
            manifest.program.unwrap().source,
            Some(PathBuf::from("program/"))
        );
        // No [accessibility] section: the declaration stays absent.
        assert_eq!(manifest.accessibility, None);
    }

    fn asset_manifest() -> String {
        format!(
            "{MANIFEST}\n[assets]\ndefault_pack = \"id://blob/blake3:{}#classic\"\n\n[[assets.slots]]\nid = \"board_tileset\"\nkind = \"tileset_grid\"\nmime_allow = [\"image/png\", \"image/webp\"]\nmax_encoded_bytes = 262144\nmax_decoded_bytes = 4194304\ntile_width = [16, 64]\ntile_height = 32\ngrid_cols = 6\ngrid_rows = 2\n",
            "a".repeat(64)
        )
    }

    fn asset_fallback_manifest(mapping: &str, alternate_kind: &str, visibility: &str) -> String {
        let primary = asset_manifest();
        let (_, slot) = primary.split_once("[[assets.slots]]").unwrap();
        let alternate = slot
            .replace("board_tileset", "board_small")
            .replace("tileset_grid", alternate_kind);
        format!(
            "{primary}\n[[assets.slots]]{alternate}{visibility}\n[assets.fallbacks]\n{mapping}\n"
        )
    }

    #[test]
    fn test_asset_fallback_resolves_only_named_slots_when_declared() {
        let absent = parse_app_manifest(&asset_manifest(), "tic-tac-toe")
            .unwrap()
            .assets
            .unwrap();
        assert!(absent.fallback_for("board_tileset").is_none());
        let source = asset_fallback_manifest("board_tileset = \"board_small\"", "tileset_grid", "");
        let assets = parse_app_manifest(&source, "tic-tac-toe")
            .unwrap()
            .assets
            .unwrap();
        assert_eq!(
            assets.fallback_for("board_tileset").unwrap().id,
            "board_small"
        );
        assert!(assets.fallback_for("board_small").is_none());
    }

    #[test]
    fn test_asset_fallback_rejects_missing_slots_cycles_and_incompatible_declarations() {
        for (mapping, kind, visibility, expected) in [
            (
                "unknown = \"board_small\"",
                "tileset_grid",
                "",
                "unknown primary slot",
            ),
            (
                "board_tileset = \"unknown\"",
                "tileset_grid",
                "",
                "unknown fallback slot",
            ),
            (
                "board_tileset = \"board_tileset\"",
                "tileset_grid",
                "",
                "cannot refer to itself",
            ),
            (
                "board_tileset = \"board_small\"\nboard_small = \"board_tileset\"",
                "tileset_grid",
                "",
                "chains are not allowed",
            ),
            (
                "board_tileset = \"board_small\"",
                "single_image",
                "",
                "same kind and visibility",
            ),
            (
                "board_tileset = \"board_small\"",
                "tileset_grid",
                "visibility = \"opt-in-peers\"\n",
                "same kind and visibility",
            ),
        ] {
            let source = asset_fallback_manifest(mapping, kind, visibility);
            let error = parse_app_manifest(&source, "tic-tac-toe").unwrap_err();
            assert!(
                format!("{error:#}").contains(expected),
                "{mapping}: {error:#}"
            );
        }
    }

    #[test]
    fn asset_slot_declaration_is_accepted_by_actual_parser() {
        // Oracle: the implemented declaration subset of Track F §1 is legal.
        let result = parse_app_manifest(&asset_manifest(), "tic-tac-toe");
        assert!(
            result.is_ok(),
            "valid asset declaration refused: {result:?}"
        );
    }

    #[test]
    fn asset_slots_are_carried_and_visibility_defaults_fail_closed() {
        // Oracle: absent visibility must never imply remote distribution.
        let manifest = parse_app_manifest(&asset_manifest(), "tic-tac-toe").unwrap();
        let assets = manifest.assets.unwrap();
        assert_eq!(assets.slots[0].visibility, AssetVisibility::LocalOnly);
        assert_eq!(assets.slots[0].kind, AssetKind::TilesetGrid);
        assert_eq!(
            assets.slots[0].tile_width,
            Some(AssetDimension::Range([16, 64]))
        );
        assert!(
            parse_app_manifest(MANIFEST, "tic-tac-toe")
                .unwrap()
                .assets
                .is_none()
        );
        for (value, expected) in [
            ("local-only", AssetVisibility::LocalOnly),
            ("opt-in-peers", AssetVisibility::OptInPeers),
            ("world-broadcast", AssetVisibility::WorldBroadcast),
        ] {
            let source = format!("{}visibility = {value:?}\n", asset_manifest());
            let parsed = parse_app_manifest(&source, "tic-tac-toe").unwrap();
            assert_eq!(parsed.assets.unwrap().slots[0].visibility, expected);
        }
        for kind in [
            "sprite_sheet",
            "tileset_grid",
            "single_image",
            "audio_cue",
            "palette",
            "word_pack",
        ] {
            let source = asset_manifest().replace("tileset_grid", kind);
            assert!(parse_app_manifest(&source, "tic-tac-toe").is_ok());
        }
        let source = asset_manifest();
        let parsed = parse_app_manifest(&source, "tic-tac-toe").unwrap();
        let roundtrip = toml::to_string(&parsed).unwrap();
        assert_eq!(
            parse_app_manifest(&roundtrip, "tic-tac-toe").unwrap(),
            parsed
        );
    }

    #[test]
    fn performance_budgets_are_optional_on_apps_and_asset_slots() {
        // Oracle: TOML's parsed representation preserves each declared limit;
        // absent declarations stay absent, so hosts add no performance cutoff.
        let absent = parse_app_manifest(&asset_manifest(), "tic-tac-toe").unwrap();
        assert_eq!(absent.performance, None);
        assert_eq!(absent.assets.unwrap().slots[0].performance, None);

        let source = format!(
            "{}\n[performance]\nmax_blob_bytes = 1000\nmax_entity_count = 80\nmax_audio_sources = 4\ncomplexity_tier = \"medium\"\n\n[assets.slots.performance]\nmax_blob_bytes = 500\nmax_entity_count = 20\nmax_audio_sources = 2\ncomplexity_tier = \"low\"\n",
            asset_manifest()
        );
        let parsed = parse_app_manifest(&source, "tic-tac-toe").unwrap();
        assert_eq!(
            parsed.performance,
            Some(PerformanceBudget {
                max_blob_bytes: Some(1000),
                max_entity_count: Some(80),
                max_audio_sources: Some(4),
                complexity_tier: Some(ComplexityTier::Medium),
            })
        );
        assert_eq!(
            parsed.assets.unwrap().slots[0].performance,
            Some(PerformanceBudget {
                max_blob_bytes: Some(500),
                max_entity_count: Some(20),
                max_audio_sources: Some(2),
                complexity_tier: Some(ComplexityTier::Low),
            })
        );
    }

    #[test]
    fn performance_budget_numeric_limits_must_be_positive() {
        // Oracle: zero is not a usable resource ceiling and must fail parsing.
        for declaration in [
            "max_blob_bytes = 0",
            "max_entity_count = 0",
            "max_audio_sources = 0",
        ] {
            let source = format!("{}\n[performance]\n{declaration}\n", asset_manifest());
            assert!(parse_app_manifest(&source, "tic-tac-toe").is_err());
        }
    }

    #[test]
    fn observed_asset_media_must_fit_both_declared_byte_ceilings() {
        let manifest = parse_app_manifest(&asset_manifest(), "tic-tac-toe").unwrap();
        let assets = manifest.assets.unwrap();
        let slot = &assets.slots[0];

        assert_eq!(
            slot.check_media_budget("Image/PNG", 262_144, 4_194_304),
            Ok(())
        );
        assert_eq!(
            slot.check_media_budget("application/json", 1, 1),
            Err(AssetMediaRefusal::Mime)
        );
        assert_eq!(
            slot.check_media_budget("image/png", 262_145, 1),
            Err(AssetMediaRefusal::EncodedBytes)
        );
        assert_eq!(
            slot.check_media_budget("image/webp", 1, 4_194_305),
            Err(AssetMediaRefusal::DecodedBytes)
        );
    }

    #[test]
    fn observed_asset_geometry_requires_declared_measurements() {
        let source = format!(
            "{}frame_width = 80\nframe_height = [16, 32]\n",
            asset_manifest()
        );
        let parsed = parse_app_manifest(&source, "tic-tac-toe").unwrap();
        let assets = parsed.assets.unwrap();
        let slot = &assets.slots[0];
        let lower = ObservedAssetGeometry {
            tile_width: Some(16),
            tile_height: Some(32),
            frame_width: Some(80),
            frame_height: Some(16),
            grid_cols: Some(6),
            grid_rows: Some(2),
        };
        assert_eq!(slot.check_media_geometry(lower), Ok(()));
        let upper = ObservedAssetGeometry {
            tile_width: Some(64),
            frame_height: Some(32),
            ..lower
        };
        assert_eq!(slot.check_media_geometry(upper), Ok(()));
        for (measured, refusal) in [
            (
                ObservedAssetGeometry {
                    tile_width: Some(65),
                    ..upper
                },
                AssetGeometryRefusal::TileWidth,
            ),
            (
                ObservedAssetGeometry {
                    frame_width: None,
                    ..upper
                },
                AssetGeometryRefusal::FrameWidth,
            ),
            (
                ObservedAssetGeometry {
                    frame_height: Some(0),
                    ..upper
                },
                AssetGeometryRefusal::FrameHeight,
            ),
            (
                ObservedAssetGeometry {
                    grid_rows: Some(1),
                    ..upper
                },
                AssetGeometryRefusal::GridRows,
            ),
        ] {
            assert_eq!(slot.check_media_geometry(measured), Err(refusal));
        }
    }

    #[test]
    fn complete_observed_asset_check_requires_budget_and_geometry() {
        let manifest = parse_app_manifest(&asset_manifest(), "tic-tac-toe").unwrap();
        let assets = manifest.assets.unwrap();
        let slot = &assets.slots[0];
        let valid = ObservedAssetMedia {
            mime: "image/png",
            encoded_bytes: 262_144,
            decoded_bytes: 4_194_304,
            alpha_coverage: None,
            geometry: ObservedAssetGeometry {
                tile_width: Some(64),
                tile_height: Some(32),
                grid_cols: Some(6),
                grid_rows: Some(2),
                ..ObservedAssetGeometry::default()
            },
        };
        assert_eq!(slot.check_observed_media(valid), Ok(()));
        let shape_missing = ObservedAssetMedia {
            geometry: ObservedAssetGeometry::default(),
            ..valid
        };
        assert_eq!(
            slot.check_observed_media(shape_missing),
            Err(ObservedAssetRefusal::Geometry(
                AssetGeometryRefusal::TileWidth
            )),
        );
        let over_budget = ObservedAssetMedia {
            decoded_bytes: 4_194_305,
            ..shape_missing
        };
        assert_eq!(
            slot.check_observed_media(over_budget),
            Err(ObservedAssetRefusal::Media(AssetMediaRefusal::DecodedBytes)),
        );
    }

    #[test]
    fn admitted_asset_is_slot_bound_and_uses_the_actual_encoded_length() {
        let manifest = parse_app_manifest(&asset_manifest(), "tic-tac-toe").unwrap();
        let assets = manifest.assets.unwrap();
        let slot = &assets.slots[0];
        let bytes = [0x89, b'P', b'N', b'G'];
        let admitted = slot
            .admit_host_measured_media(
                &bytes,
                ObservedAssetMedia {
                    mime: "image/png",
                    encoded_bytes: 0,
                    decoded_bytes: 4096,
                    geometry: ObservedAssetGeometry {
                        tile_width: Some(16),
                        tile_height: Some(32),
                        grid_cols: Some(6),
                        grid_rows: Some(2),
                        ..ObservedAssetGeometry::default()
                    },
                    alpha_coverage: None,
                },
            )
            .unwrap();
        assert_eq!(admitted.slot_id(), "board_tileset");
        assert_eq!(admitted.bytes(), &bytes);
        assert_eq!(admitted.mime(), "image/png");
        assert_eq!(admitted.decoded_bytes(), 4096);
    }

    #[test]
    fn tight_grid_matches_every_pixel_and_never_wraps_dimensions() {
        let mut slot = parse_app_manifest(&asset_manifest(), "tic-tac-toe")
            .unwrap()
            .assets
            .unwrap()
            .slots
            .remove(0);
        let tiles = ObservedAssetGeometry {
            tile_width: Some(16),
            tile_height: Some(32),
            grid_cols: Some(6),
            grid_rows: Some(2),
            ..ObservedAssetGeometry::default()
        };
        assert_eq!(slot.check_tight_image_grid(tiles, 96, 64), Ok(()));
        assert_eq!(
            slot.check_tight_image_grid(tiles, 97, 64),
            Err(TightImageGridRefusal::ImageWidth)
        );
        assert_eq!(
            slot.check_tight_image_grid(tiles, 96, 63),
            Err(TightImageGridRefusal::ImageHeight)
        );
        assert_eq!(
            slot.check_tight_image_grid(
                ObservedAssetGeometry {
                    grid_cols: Some(7),
                    ..tiles
                },
                112,
                64
            ),
            Err(TightImageGridRefusal::Geometry(
                AssetGeometryRefusal::GridColumns
            ))
        );

        slot.kind = AssetKind::SpriteSheet;
        slot.tile_width = None;
        slot.tile_height = None;
        slot.grid_cols = None;
        let frames = ObservedAssetGeometry {
            frame_width: Some(32),
            frame_height: Some(8),
            ..tiles
        };
        assert_eq!(slot.check_tight_image_grid(frames, 192, 16), Ok(()));
        assert_eq!(
            slot.check_tight_image_grid(
                ObservedAssetGeometry {
                    frame_width: None,
                    ..frames
                },
                192,
                16
            ),
            Err(TightImageGridRefusal::MissingGeometry)
        );
        assert_eq!(
            slot.check_tight_image_grid(
                ObservedAssetGeometry {
                    frame_width: Some(1 << 31),
                    grid_cols: Some(2),
                    ..frames
                },
                0,
                16
            ),
            Err(TightImageGridRefusal::ImageWidth)
        );
        slot.kind = AssetKind::SingleImage;
        assert_eq!(
            slot.check_tight_image_grid(frames, 192, 16),
            Err(TightImageGridRefusal::UnsupportedSlot)
        );
    }

    #[test]
    fn padded_grid_counts_outer_edges_and_only_gaps_between_cells() {
        let mut slot = parse_app_manifest(&asset_manifest(), "tic-tac-toe")
            .unwrap()
            .assets
            .unwrap()
            .slots
            .remove(0);
        let tiles = ObservedAssetGeometry {
            tile_width: Some(16),
            tile_height: Some(32),
            grid_cols: Some(6),
            grid_rows: Some(2),
            ..ObservedAssetGeometry::default()
        };
        let gaps = ObservedImageGridSpacing {
            left: 3,
            right: 4,
            top: 1,
            bottom: 2,
            horizontal_gap: 2,
            vertical_gap: 3,
        };
        assert_eq!(slot.check_padded_image_grid(tiles, gaps, 113, 70), Ok(()));
        assert_eq!(
            slot.check_padded_image_grid(tiles, gaps, 115, 70),
            Err(TightImageGridRefusal::ImageWidth)
        );
        assert_eq!(
            slot.check_padded_image_grid(tiles, gaps, 113, 73),
            Err(TightImageGridRefusal::ImageHeight)
        );
        assert_eq!(
            slot.check_tight_image_grid(tiles, 113, 70),
            Err(TightImageGridRefusal::ImageWidth)
        );

        slot.kind = AssetKind::SpriteSheet;
        slot.tile_width = None;
        slot.tile_height = None;
        slot.grid_cols = None;
        slot.grid_rows = None;
        let one = ObservedAssetGeometry {
            frame_width: Some(32),
            frame_height: Some(8),
            grid_cols: Some(1),
            grid_rows: Some(1),
            ..ObservedAssetGeometry::default()
        };
        assert_eq!(slot.check_padded_image_grid(one, gaps, 39, 11), Ok(()));
        let huge = ObservedAssetGeometry {
            frame_width: Some(u32::MAX),
            grid_cols: Some(u32::MAX),
            ..one
        };
        let huge_gaps = ObservedImageGridSpacing {
            horizontal_gap: u32::MAX,
            ..gaps
        };
        assert_eq!(
            slot.check_padded_image_grid(huge, huge_gaps, u32::MAX, 11),
            Err(TightImageGridRefusal::ImageWidth)
        );
    }

    #[test]
    fn alpha_coverage_uses_exact_pixel_ratios_and_requires_a_measurement() {
        let source = format!("{}min_alpha_coverage_bps = 2500\n", asset_manifest());
        let manifest = parse_app_manifest(&source, "tic-tac-toe").unwrap();
        let assets = manifest.assets.unwrap();
        let slot = &assets.slots[0];
        assert_eq!(slot.min_alpha_coverage_bps, Some(2500));
        let observed = ObservedAssetMedia {
            mime: "image/png",
            encoded_bytes: 1_024,
            decoded_bytes: 4_096,
            geometry: ObservedAssetGeometry {
                tile_width: Some(64),
                tile_height: Some(32),
                grid_cols: Some(6),
                grid_rows: Some(2),
                ..ObservedAssetGeometry::default()
            },
            alpha_coverage: None,
        };
        let refused = Err(ObservedAssetRefusal::AlphaCoverage);
        assert_eq!(slot.check_observed_media(observed), refused);
        for (nontransparent_pixels, pixels, expected) in [
            (25, 100, Ok(())),
            (24, 100, refused),
            (101, 100, refused),
            (0, 0, refused),
            (u64::MAX, u64::MAX, Ok(())),
        ] {
            let sample = ObservedAlphaCoverage {
                pixels,
                nontransparent_pixels,
            };
            assert_eq!(
                slot.check_observed_media(ObservedAssetMedia {
                    alpha_coverage: Some(sample),
                    ..observed
                }),
                expected
            );
        }
    }

    #[test]
    fn invalid_asset_declarations_are_rejected() {
        // Oracle: closed schema and static validity rules in the declaration contract.
        let valid = asset_manifest();
        for invalid in [
            valid.replace("tileset_grid", "movie"),
            format!("{valid}visibility = \"everyone\"\n"),
            format!("{valid}min_alpha_coverage = 0.15\n"),
            format!("{valid}min_alpha_coverage_bps = 10001\n"),
            format!("{valid}min_alpha_coverage_bps = -1\n"),
            format!(
                "{}min_alpha_coverage_bps = 0\n",
                valid.replace("tileset_grid", "audio_cue")
            ),
            valid.replace("board_tileset", " board_tileset"),
            valid.replace("board_tileset", "board/tileset"),
            valid.replace("board_tileset", ""),
            valid.replace("max_encoded_bytes = 262144", "max_encoded_bytes = 0"),
            valid.replace("max_decoded_bytes = 4194304", "max_decoded_bytes = -1"),
            valid.replace("max_decoded_bytes = 4194304", "max_decoded_bytes = 0"),
            valid.replace("[\"image/png\", \"image/webp\"]", "[]"),
            valid.replace("image/webp", "image/png"),
            valid.replace("image/webp", "*/*"),
            valid.replace("image/webp", "image/ webp"),
            valid.replace("tile_height = 32", "tile_height = 0"),
            valid.replace("[16, 64]", "[64, 16]"),
            valid.replace("grid_cols = 6", "grid_cols = 0"),
            valid.replace("grid_rows = 2", ""),
            valid.replace("#classic", "#"),
            valid.replace("#classic", "#two#labels"),
            valid.replace("id://blob/blake3:", "https://example.com/"),
            valid.replace("default_pack =", "unknown ="),
            valid.replace("[[assets.slots]]", "unknown = true\n[[assets.slots]]"),
        ] {
            assert!(
                parse_app_manifest(&invalid, "tic-tac-toe").is_err(),
                "accepted {invalid}"
            );
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn asset_digest_shape_matches_full_hex_oracle(digest in "[a-g0-9]{0,80}") {
            // Oracle: exactly 64 ASCII hex digits, independent of URI parsing.
            let source = asset_manifest().replace(&"a".repeat(64), &digest);
            let expected = digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit());
            prop_assert_eq!(parse_app_manifest(&source, "tic-tac-toe").is_ok(), expected);
        }

        #[test]
        fn asset_dimension_bounds_match_inclusive_interval_oracle(min in 0u32..100, max in 0u32..100) {
            // Oracle: nonempty positive inclusive interval.
            let source = asset_manifest().replace("[16, 64]", &format!("[{min}, {max}]"));
            prop_assert_eq!(parse_app_manifest(&source, "tic-tac-toe").is_ok(), min > 0 && min <= max);
        }

        #[test]
        fn asset_slot_ids_are_unique_oracle(id in "[a-z][a-z0-9_-]{0,30}") {
            // Oracle: repeating any valid named slot must fail, independent of content.
            let source = asset_manifest().replace("board_tileset", &id);
            prop_assert!(parse_app_manifest(&source, "tic-tac-toe").is_ok());
            let (_, slot) = source.split_once("[[assets.slots]]").unwrap();
            let duplicated = format!("{source}\n[[assets.slots]]{slot}");
            prop_assert!(parse_app_manifest(&duplicated, "tic-tac-toe").is_err());
        }

        #[test]
        fn admitted_media_obeys_actual_byte_length_oracle(encoded_len in 0usize..=160, ceiling in 1u64..=128) {
            // Oracle: admission respects the actual byte slice length even when the
            // host's encoded_bytes measurement is stale or forged.
            let manifest = parse_app_manifest(&asset_manifest(), "tic-tac-toe").unwrap();
            let mut slot = manifest.assets.unwrap().slots.remove(0);
            slot.max_encoded_bytes = ceiling;
            let bytes = vec![0; encoded_len];
            let observed = ObservedAssetMedia {
                mime: "image/png",
                encoded_bytes: 0,
                decoded_bytes: 4096,
                geometry: ObservedAssetGeometry {
                    tile_width: Some(16),
                    tile_height: Some(32),
                    grid_cols: Some(6),
                    grid_rows: Some(2),
                    ..ObservedAssetGeometry::default()
                },
                alpha_coverage: None,
            };
            prop_assert_eq!(
                slot.admit_host_measured_media(&bytes, observed).is_ok(),
                encoded_len as u64 <= ceiling,
            );
        }
    }

    #[test]
    fn parses_accessibility_section() {
        // The chip8 declaration (#18854), verbatim field values.
        let source = format!(
            "{MANIFEST}\n[accessibility]\ninput_modalities = [\"keypad\"]\ntiming_pressure = \"blocking-wait\"\ncolour_dependence = \"none\"\ntext_alternatives = \"full\"\n"
        );
        let manifest = parse_app_manifest(&source, "tic-tac-toe").unwrap();
        let accessibility = manifest.accessibility.unwrap();
        assert_eq!(accessibility.input_modalities, ["keypad"]);
        assert_eq!(
            accessibility.timing_pressure,
            Some("blocking-wait".to_string())
        );
        assert_eq!(accessibility.colour_dependence, Some("none".to_string()));
        assert_eq!(accessibility.text_alternatives, Some("full".to_string()));
    }

    #[test]
    fn parses_and_carries_curator_section() {
        let source = format!(
            "{MANIFEST}\n[curator]\nnamespace = \"gemini/captures\"\nkinds = [\"gemini-page\", \"gemini-link\"]\nquota = 500\n"
        );
        let curator = parse_app_manifest(&source, "tic-tac-toe")
            .unwrap()
            .curator
            .unwrap();
        assert_eq!(curator.namespace, "gemini/captures");
        assert_eq!(curator.kinds, ["gemini-page", "gemini-link"]);
        assert_eq!(curator.quota, 500);
        assert_eq!(
            parse_app_manifest(MANIFEST, "tic-tac-toe").unwrap().curator,
            None
        );
        let unknown = format!("{source}mandate = \"all\"\n");
        assert!(parse_app_manifest(&unknown, "tic-tac-toe").is_err());
    }

    #[test]
    fn checked_in_gemini_viewer_manifest_declares_its_curator_grant() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/gemini-viewer/app.toml");
        let source = fs::read_to_string(path).unwrap();
        let manifest = parse_app_manifest(&source, "gemini-viewer").unwrap();
        assert!(manifest.curator.is_some());
    }

    #[test]
    fn parses_and_carries_bridge_section() {
        let source = format!(
            "{MANIFEST}\n[bridge]\nnamespace = \"irc/messages\"\nkinds = [\"irc-message\", \"irc-reply\"]\nquota = 64\nchannels = [\"#id\"]\ncapture_ttl_seconds = 600\n"
        );
        let bridge = parse_app_manifest(&source, "tic-tac-toe")
            .unwrap()
            .bridge
            .unwrap();
        assert_eq!(bridge.namespace, "irc/messages");
        assert_eq!(bridge.kinds, ["irc-message", "irc-reply"]);
        assert_eq!(bridge.quota, 64);
        assert_eq!(bridge.channels, ["#id"]);
        assert_eq!(bridge.capture_ttl_seconds, 600);
        assert_eq!(
            parse_app_manifest(MANIFEST, "tic-tac-toe").unwrap().bridge,
            None
        );
        let unknown = format!("{source}network = \"example-net\"\n");
        assert!(parse_app_manifest(&unknown, "tic-tac-toe").is_err());
    }

    #[test]
    fn checked_in_irc_manifest_declares_its_bridge() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/irc/app.toml");
        let source = fs::read_to_string(path).unwrap();
        let manifest = parse_app_manifest(&source, "irc").unwrap();
        assert!(manifest.bridge.is_some());
    }

    #[test]
    fn accessibility_section_rejects_unknown_fields() {
        let source = format!("{MANIFEST}\n[accessibility]\nhearing_loop = true\n");
        assert!(parse_app_manifest(&source, "tic-tac-toe").is_err());
    }

    #[test]
    fn input_event_allowlists_accept_supported_events_and_web_menu_opt_in() {
        let source = MANIFEST.replace(
            "route = \"/tic-tac-toe\"",
            "route = \"/tic-tac-toe\"\ncontext_menu = \"app\"\n\n[interfaces.input]\nnative = [\"press\", \"release\", \"drag\", \"scroll\", \"long_press\", \"secondary_press\"]\nweb = [\"press\", \"release\", \"hover_enter\", \"hover_leave\", \"secondary_press\"]\ntui = [\"press\", \"release\", \"drag\", \"scroll\", \"hover_enter\", \"hover_leave\"]\nandroid = [\"press\", \"release\", \"drag\", \"scroll\", \"long_press\"]",
        );
        let manifest = parse_app_manifest(&source, "tic-tac-toe").unwrap();
        let input = manifest.interfaces.input.unwrap();
        assert_eq!(
            input.web,
            [
                "press",
                "release",
                "hover_enter",
                "hover_leave",
                "secondary_press"
            ]
        );
    }

    #[test]
    fn input_event_allowlists_refuse_unsupported_events_with_named_reasons() {
        for (environment, event, reason) in [
            ("web", "secondary_press", "context_menu_not_claimed"),
            ("android", "hover_enter", "hover_unsupported"),
            ("tui", "long_press", "no_timing_source"),
            ("android", "pinch", "gesture_not_in_subset"),
            ("android", "mystery", "unknown_or_unsupported_event"),
        ] {
            let source = MANIFEST.replace(
                "route = \"/tic-tac-toe\"",
                &format!(
                    "route = \"/tic-tac-toe\"\n\n[interfaces.input]\n{environment} = [{event:?}]"
                ),
            );
            let error = parse_app_manifest(&source, "tic-tac-toe").unwrap_err();
            assert!(
                error.to_string().contains(reason),
                "{environment} {event} must be refused as {reason}: {error:#}"
            );
        }
    }

    #[test]
    fn web_assets_and_pages_are_gated() {
        let with = |extra: &str| {
            MANIFEST.replace(
                "route = \"/tic-tac-toe\"",
                &format!("route = \"/tic-tac-toe\"\n{extra}"),
            )
        };
        let manifest = parse_app_manifest(
            &with("assets = [\"index.html\", \"assets/app.js\"]\npages = \"single\""),
            "tic-tac-toe",
        )
        .unwrap();
        let web = manifest.interfaces.web.unwrap();
        assert_eq!(web.assets, ["index.html", "assets/app.js"]);
        assert_eq!(web.pages.as_deref(), Some("single"));
        for (extra, needle) in [
            ("pages = \"spa\"", "interfaces.web.pages"),
            ("assets = [\"../secret\"]", "interfaces.web.assets"),
            ("assets = [\"/etc/passwd\"]", "interfaces.web.assets"),
            ("assets = [\"a.js\", \"a.js\"]", "interfaces.web.assets"),
            ("assets = [\"a/./b.js\"]", "interfaces.web.assets"),
        ] {
            let error = parse_app_manifest(&with(extra), "tic-tac-toe")
                .unwrap_err()
                .to_string();
            assert!(error.contains(needle), "{extra}: {error}");
        }
    }

    #[cfg(feature = "web")]
    #[test]
    fn run_apps_carry_presentation_assets_and_folder() {
        let source = MANIFEST.replace(
            "route = \"/tic-tac-toe\"",
            "route = \"/tic-tac-toe\"\nassets = [\"index.html\"]\npages = \"single\"",
        );
        let app = DiscoveredApp {
            path: PathBuf::from("/apps/tic-tac-toe"),
            manifest: parse_app_manifest(&source, "tic-tac-toe").unwrap(),
        };
        let apps = run_apps(&[app]);
        let run = &apps["tic-tac-toe"];
        assert_eq!(run.client_side, ["index.html"]);
        assert_eq!(run.pages, id_web::presentation::Pages::Single);
        assert_eq!(run.root.as_deref(), Some(Path::new("/apps/tic-tac-toe")));
    }

    #[cfg(feature = "web")]
    #[test]
    fn discovered_run_manifest_reads_assets_from_the_app_folder() {
        let root = tempfile::tempdir().unwrap();
        let source = format!("{MANIFEST}assets = [\"index.html\"]\npages = \"single\"\n");
        write_discoverable_app(root.path(), "tic-tac-toe", &source);
        let asset_path = root.path().join("tic-tac-toe/index.html");
        fs::write(&asset_path, "<p>First</p>").unwrap();

        let discovered = discover_apps(root.path());
        assert!(discovered.errors.is_empty(), "{:?}", discovered.errors);
        assert_eq!(discovered.apps.len(), 1);
        let apps = run_apps(&discovered.apps);
        let run = &apps["tic-tac-toe"];
        let manifest = id_web::presentation::manifest_document(run).unwrap();
        assert_eq!(manifest["app"], "tic-tac-toe");
        assert_eq!(manifest["pages"], "single");
        let assets = manifest["assets"].as_array().unwrap();
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0]["path"], "index.html");
        assert_eq!(assets[0]["content_type"], "text/html");
        let hash = assets[0]["hash"].as_str().unwrap();
        assert_eq!(
            assets[0]["url"],
            format!("/v1/apps/tic-tac-toe/assets/index.html?v={hash}")
        );

        fs::write(&asset_path, "<p>Second</p>").unwrap();
        let updated = id_web::presentation::manifest_document(run).unwrap();
        assert_ne!(updated["assets"][0]["hash"], assets[0]["hash"]);

        fs::remove_file(&asset_path).unwrap();
        let error = id_web::presentation::manifest_document(run).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    }

    const TRANSPORT: &str = "\n[platforms.transport]\nlatency_class = \"realtime\"\ntarget_tick_hz = 20\nmax_comfortable_rtt_ms = 150\npreferred_carriers = [\"quic\", \"ws\"]\ndegraded_carriers = [\"poll\"]\n";

    #[test]
    fn parses_platforms_transport_section() {
        use id_caps::transport_suitability::{DeliveryCarrier, LatencyClass};
        let manifest =
            parse_app_manifest(&format!("{MANIFEST}{TRANSPORT}"), "tic-tac-toe").unwrap();
        let transport = manifest.platforms.unwrap().transport.unwrap();
        assert_eq!(transport.latency_class, LatencyClass::Realtime);
        assert_eq!(transport.target_tick_hz, Some(20));
        assert_eq!(transport.degraded_carriers, [DeliveryCarrier::Poll]);
        // No [platforms.transport]: the declaration stays absent.
        let plain = parse_app_manifest(MANIFEST, "tic-tac-toe").unwrap();
        assert!(plain.platforms.is_none());
    }

    #[test]
    fn orbit_manual_lockstep_advises_push_without_blocking_polling() {
        use id_caps::transport_suitability::{
            ClientTransport, DeliveryCarrier, LatencyClass, TransportWarningKind,
            transport_preflight,
        };

        let manifest =
            parse_app_manifest(include_str!("../../../apps/orbit/app.toml"), "orbit").unwrap();
        let transport = manifest.platforms.unwrap().transport.unwrap();
        assert_eq!(transport.latency_class, LatencyClass::Interactive);
        assert_eq!(transport.target_tick_hz, None);
        assert_eq!(transport.max_comfortable_rtt_ms, None);
        assert_eq!(transport.min_carrier_tier, None);
        let client = ClientTransport {
            carrier: DeliveryCarrier::Poll,
            poll_interval_ms: Some(1000),
            rtt_ms: Some(200),
            carrier_tier: Some(0),
        };
        let advisory = transport_preflight(&transport, &client);
        assert!(!advisory.blocks());
        assert!(advisory.warnings.iter().any(|warning| {
            warning.kind == TransportWarningKind::DegradedCarrier
                && warning.message.contains("next visible tick")
        }));
        assert_eq!(advisory.upgrade_hints, [DeliveryCarrier::WebSocket]);
        let push = transport_preflight(
            &transport,
            &ClientTransport {
                carrier: DeliveryCarrier::WebSocket,
                ..client
            },
        );
        assert!(push.warnings.is_empty());
        assert!(push.upgrade_hints.is_empty());
    }

    #[test]
    fn invalid_platforms_transport_is_refused() {
        for (bad, replacement, expected) in [
            (
                "target_tick_hz = 20",
                "target_tick_hz = 0",
                "target_tick_hz",
            ),
            (
                "degraded_carriers = [\"poll\"]",
                "degraded_carriers = [\"ws\"]",
                "both preferred and degraded",
            ),
            (
                "latency_class = \"realtime\"",
                "latency_class = \"warp\"",
                "warp",
            ),
        ] {
            let source = format!("{MANIFEST}{}", TRANSPORT.replace(bad, replacement));
            let error = format!(
                "{:#}",
                parse_app_manifest(&source, "tic-tac-toe").unwrap_err()
            );
            assert!(error.contains(expected), "{replacement}: {error}");
        }
    }

    #[cfg(feature = "web")]
    #[test]
    fn run_apps_carry_the_transport_declaration() {
        let app = DiscoveredApp {
            path: PathBuf::from("/apps/tic-tac-toe"),
            manifest: parse_app_manifest(&format!("{MANIFEST}{TRANSPORT}"), "tic-tac-toe").unwrap(),
        };
        let apps = run_apps(&[app]);
        let document = serde_json::to_value(&apps["tic-tac-toe"]).unwrap();
        assert_eq!(document["transport"]["latency_class"], "realtime");
        assert_eq!(
            document["transport"]["preferred_carriers"],
            serde_json::json!(["quic", "ws"])
        );
        let plain = DiscoveredApp {
            path: PathBuf::from("/apps/tic-tac-toe"),
            manifest: parse_app_manifest(MANIFEST, "tic-tac-toe").unwrap(),
        };
        let document = serde_json::to_value(&run_apps(&[plain])["tic-tac-toe"]).unwrap();
        assert!(document.get("transport").is_none());
    }

    #[test]
    fn missing_input_interface_keeps_existing_keyboard_only_manifest_valid() {
        let manifest = parse_app_manifest(MANIFEST, "tic-tac-toe").unwrap();
        assert!(manifest.interfaces.input.is_none());
    }

    #[test]
    fn web_route_and_socket_must_be_safe_absolute_paths() {
        for route in ["/a/../b", "/a b", "/a?query", "/a#fragment"] {
            let source =
                MANIFEST.replace("route = \"/tic-tac-toe\"", &format!("route = {route:?}"));
            let error = parse_app_manifest(&source, "tic-tac-toe").unwrap_err();
            assert!(error.to_string().contains("interfaces.web.route"));
        }

        let absolute_url_socket = MANIFEST.replace(
            "route = \"/tic-tac-toe\"",
            "route = \"/tic-tac-toe\"\nsocket = \"https://example.test/socket\"",
        );
        let error = parse_app_manifest(&absolute_url_socket, "tic-tac-toe").unwrap_err();
        assert!(error.to_string().contains("interfaces.web.socket"));

        let valid_socket = MANIFEST.replace(
            "route = \"/tic-tac-toe\"",
            "route = \"/tic-tac-toe\"\nsocket = \"/ws/world\"",
        );
        assert!(parse_app_manifest(&valid_socket, "tic-tac-toe").is_ok());
    }

    #[test]
    fn web_route_edge_spellings_are_rejected() {
        // Phase 4 disposition 3 (#4203): `/`, a trailing slash, and
        // doubled separators fail the shape rule for route and socket.
        for route in ["/", "/tic-tac-toe/", "/tic-tac-toe//x", "//tic-tac-toe"] {
            let source =
                MANIFEST.replace("route = \"/tic-tac-toe\"", &format!("route = {route:?}"));
            let error = parse_app_manifest(&source, "tic-tac-toe").unwrap_err();
            assert!(
                error.to_string().contains("interfaces.web.route"),
                "route {route:?} rejection names the field: {error:#}"
            );
        }
        let trailing_socket = MANIFEST.replace(
            "route = \"/tic-tac-toe\"",
            "route = \"/tic-tac-toe\"\nsocket = \"/ws/world/\"",
        );
        let error = parse_app_manifest(&trailing_socket, "tic-tac-toe").unwrap_err();
        assert!(error.to_string().contains("interfaces.web.socket"));
    }

    #[test]
    fn test_web_route_dot_segments_are_rejected() {
        // #5427: a `.` segment is an alternate spelling of the path
        // without it (RFC 3986 remove_dot_segments), so it fails the
        // shape rule for route and socket alike, while a dotted name
        // that is not a whole segment stays legal.
        for route in ["/./tic-tac-toe", "/tic-tac-toe/./x", "/tic-tac-toe/."] {
            let source =
                MANIFEST.replace("route = \"/tic-tac-toe\"", &format!("route = {route:?}"));
            let error = parse_app_manifest(&source, "tic-tac-toe").unwrap_err();
            assert!(
                error.to_string().contains("interfaces.web.route"),
                "route {route:?} rejection names the field: {error:#}"
            );
        }
        let dot_socket = MANIFEST.replace(
            "route = \"/tic-tac-toe\"",
            "route = \"/tic-tac-toe\"\nsocket = \"/ws/./world\"",
        );
        let error = parse_app_manifest(&dot_socket, "tic-tac-toe").unwrap_err();
        assert!(error.to_string().contains("interfaces.web.socket"));

        let dotted_names = MANIFEST.replace(
            "route = \"/tic-tac-toe\"",
            "route = \"/tic-tac-toe\"\nsocket = \"/ws/world.min\"",
        );
        assert!(parse_app_manifest(&dotted_names, "tic-tac-toe").is_ok());
    }

    #[test]
    fn checked_in_tic_tac_toe_manifest_remains_valid() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/tic-tac-toe/app.toml");
        let source = fs::read_to_string(path).unwrap();
        let manifest = parse_app_manifest(&source, "tic-tac-toe").unwrap();
        assert_eq!(manifest.interfaces.web.unwrap().route, "/tic-tac-toe");
    }

    #[test]
    fn discovery_keeps_first_duplicate_route_and_names_loser() {
        let root = tempfile::tempdir().unwrap();
        write_discoverable_app(
            root.path(),
            "a-first",
            &manifest_with_web("a-first", "/same", None),
        );
        write_discoverable_app(
            root.path(),
            "b-second",
            &manifest_with_web("b-second", "/same", None),
        );

        let discovery = discover_apps(root.path());

        assert_eq!(discovery.apps.len(), 1);
        assert_eq!(discovery.apps[0].manifest.app.id, "a-first");
        assert_eq!(discovery.errors.len(), 1);
        assert_eq!(
            discovery.errors[0],
            format!(
                "{}: app \"b-second\" duplicates interfaces.web.route \"/same\" already registered by app \"a-first\"; app not registered",
                root.path().join("b-second/app.toml").display()
            )
        );
    }

    #[test]
    fn discovery_keeps_first_duplicate_socket_and_names_loser() {
        let root = tempfile::tempdir().unwrap();
        write_discoverable_app(
            root.path(),
            "a-first",
            &manifest_with_web("a-first", "/first", Some("/ws/shared")),
        );
        write_discoverable_app(
            root.path(),
            "b-second",
            &manifest_with_web("b-second", "/second", Some("/ws/shared")),
        );

        let discovery = discover_apps(root.path());

        assert_eq!(discovery.apps.len(), 1);
        assert_eq!(discovery.apps[0].manifest.app.id, "a-first");
        assert_eq!(discovery.errors.len(), 1);
        assert_eq!(
            discovery.errors[0],
            format!(
                "{}: app \"b-second\" duplicates interfaces.web.socket \"/ws/shared\" already registered by app \"a-first\"; app not registered",
                root.path().join("b-second/app.toml").display()
            )
        );
    }

    #[test]
    fn parse_rejects_self_route_equal_socket() {
        // #6454 (X3): the binding layer rejects a single section whose
        // route and socket name the same path; parse rejects it too.
        let source = manifest_with_web("solo", "/same", Some("/same"));
        let error = parse_app_manifest(&source, "solo").unwrap_err();
        assert!(
            error.to_string().contains("both bind"),
            "self route==socket rejection names the rule: {error:#}"
        );
        assert!(error.to_string().contains("/same"));
    }

    #[test]
    fn discovery_rejects_route_colliding_with_registered_socket() {
        // #6454 (X1): a-first registers socket /shared; b-second's route
        // /shared collides in the single binding namespace.
        let root = tempfile::tempdir().unwrap();
        write_discoverable_app(
            root.path(),
            "a-first",
            &manifest_with_web("a-first", "/a", Some("/shared")),
        );
        write_discoverable_app(
            root.path(),
            "b-second",
            &manifest_with_web("b-second", "/shared", None),
        );

        let discovery = discover_apps(root.path());

        assert_eq!(discovery.apps.len(), 1);
        assert_eq!(discovery.apps[0].manifest.app.id, "a-first");
        assert_eq!(discovery.errors.len(), 1);
        assert_eq!(
            discovery.errors[0],
            format!(
                "{}: app \"b-second\" route \"/shared\" (interfaces.web.route) collides with interfaces.web.socket already registered by app \"a-first\"; app not registered",
                root.path().join("b-second/app.toml").display()
            )
        );
    }

    #[test]
    fn discovery_rejects_socket_colliding_with_registered_route() {
        // #6454 (X2): a-first registers route /shared; b-second's socket
        // /shared collides in the single binding namespace.
        let root = tempfile::tempdir().unwrap();
        write_discoverable_app(
            root.path(),
            "a-first",
            &manifest_with_web("a-first", "/shared", None),
        );
        write_discoverable_app(
            root.path(),
            "b-second",
            &manifest_with_web("b-second", "/b", Some("/shared")),
        );

        let discovery = discover_apps(root.path());

        assert_eq!(discovery.apps.len(), 1);
        assert_eq!(discovery.apps[0].manifest.app.id, "a-first");
        assert_eq!(discovery.errors.len(), 1);
        assert_eq!(
            discovery.errors[0],
            format!(
                "{}: app \"b-second\" socket \"/shared\" (interfaces.web.socket) collides with interfaces.web.route already registered by app \"a-first\"; app not registered",
                root.path().join("b-second/app.toml").display()
            )
        );
    }

    #[test]
    fn web_binding_index_uses_constant_lookups_with_large_registry() {
        let mut index = WebBindingIndex::default();
        for owner_index in 0..10_000 {
            let web = WebInterface {
                mode: "adapter".to_owned(),
                route: format!("/apps/{owner_index}"),
                socket: Some(format!("/ws/{owner_index}")),
                context_menu: None,
                assets: Vec::new(),
                pages: None,
            };
            index.register(&web, owner_index);
        }

        let candidate = WebInterface {
            mode: "adapter".to_owned(),
            route: "/apps/candidate".to_owned(),
            socket: Some("/ws/candidate".to_owned()),
            context_menu: None,
            assets: Vec::new(),
            pages: None,
        };
        assert_eq!(index.first_conflict(&candidate), None);
        // Oracle: each checked map access increments the test-only counter.
        // A route and socket candidate use exactly four lookups regardless
        // of the number of already-registered apps; there is no timing bound.
        assert_eq!(index.lookup_count(), 4);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]
        /// #6454 Codex finding on PR #6470: the cross-kind uniqueness
        /// invariant needs generated coverage, not only fixed examples.
        /// Generate app sequences whose routes/sockets collide across
        /// kinds and compare discovery against a sorted, first-wins
        /// reference model over the single binding namespace.
        #[test]
        fn discovery_cross_kind_namespace_matches_first_wins_model(
            specs in proptest::collection::vec(
                (0usize..4, proptest::option::of(0usize..4)),
                0..9,
            )
        ) {
            const PATHS: [&str; 4] = ["/a", "/b", "/c", "/d"];
            let root = tempfile::tempdir().unwrap();
            for (index, (route, socket)) in specs.iter().enumerate() {
                let id = format!("app-{index:02}");
                write_discoverable_app(
                    root.path(),
                    &id,
                    &manifest_with_web(&id, PATHS[*route], (*socket).map(|s| PATHS[s])),
                );
            }
            // Reference model: folders scan in sort order (the
            // zero-padded ids sort in generation order); an app is
            // rejected when its route or socket is already claimed in
            // the shared namespace, or when route == socket (the parse
            // rejection); otherwise it claims both of its paths.
            let mut claimed: Vec<&str> = Vec::new();
            let mut accepted: Vec<String> = Vec::new();
            let mut rejected: Vec<String> = Vec::new();
            for (index, (route, socket)) in specs.iter().enumerate() {
                let id = format!("app-{index:02}");
                let route = PATHS[*route];
                let socket = (*socket).map(|s| PATHS[s]);
                let self_collision = socket == Some(route);
                let namespace_collision = claimed.contains(&route)
                    || socket.is_some_and(|s| claimed.contains(&s));
                if self_collision || namespace_collision {
                    rejected.push(id);
                } else {
                    claimed.push(route);
                    if let Some(s) = socket {
                        claimed.push(s);
                    }
                    accepted.push(id);
                }
            }
            let discovery = discover_apps(root.path());
            let found: Vec<&str> = discovery
                .apps
                .iter()
                .map(|app| app.manifest.app.id.as_str())
                .collect();
            prop_assert_eq!(
                found,
                accepted.iter().map(String::as_str).collect::<Vec<_>>()
            );
            // Rejection isolation: exactly one named error per rejected
            // app, in scan order, and no other errors.
            prop_assert_eq!(discovery.errors.len(), rejected.len());
            for (error, id) in discovery.errors.iter().zip(&rejected) {
                prop_assert!(
                    error.contains(id.as_str()),
                    "error names the rejected app {id}: {error}"
                );
            }
            // Namespace uniqueness across the registered set.
            let mut bound: Vec<&str> = Vec::new();
            for app in &discovery.apps {
                let web = app.manifest.interfaces.web.as_ref().unwrap();
                bound.push(web.route.as_str());
                if let Some(socket) = &web.socket {
                    bound.push(socket.as_str());
                }
            }
            let mut unique = bound.clone();
            unique.sort_unstable();
            unique.dedup();
            prop_assert_eq!(bound.len(), unique.len());
        }
    }

    #[test]
    fn discovery_rejects_self_route_equal_socket() {
        // #6454 (X3) at discovery: the app is not registered and the
        // named parse error surfaces as its per-app error.
        let root = tempfile::tempdir().unwrap();
        write_discoverable_app(
            root.path(),
            "a-solo",
            &manifest_with_web("a-solo", "/same", Some("/same")),
        );

        let discovery = discover_apps(root.path());

        assert_eq!(discovery.apps.len(), 0);
        assert_eq!(discovery.errors.len(), 1);
        assert!(discovery.errors[0].contains("both bind"));
    }

    #[test]
    fn discovery_registers_distinct_cross_kind_paths() {
        // #6454 (C3 control): route/socket pairs that share no path
        // across kinds register fully.
        let root = tempfile::tempdir().unwrap();
        write_discoverable_app(
            root.path(),
            "a-first",
            &manifest_with_web("a-first", "/a", Some("/ws/a")),
        );
        write_discoverable_app(
            root.path(),
            "b-second",
            &manifest_with_web("b-second", "/b", Some("/ws/b")),
        );

        let discovery = discover_apps(root.path());

        assert_eq!(discovery.apps.len(), 2);
        assert_eq!(discovery.errors, [] as [String; 0]);
    }

    #[test]
    fn rejects_unknown_fields_at_nested_levels() {
        let unknown_app = MANIFEST.replace(
            "name = \"Tic Tac Toe\"",
            "name = \"Tic Tac Toe\"\nextra = true",
        );
        assert!(parse_app_manifest(&unknown_app, "tic-tac-toe").is_err());
        let unknown_web = MANIFEST.replace(
            "route = \"/tic-tac-toe\"",
            "route = \"/tic-tac-toe\"\nextra = true",
        );
        assert!(parse_app_manifest(&unknown_web, "tic-tac-toe").is_err());
    }

    #[test]
    fn rejects_folder_id_mismatch_and_unsafe_source() {
        assert!(parse_app_manifest(MANIFEST, "other-app").is_err());
        let unsafe_source = MANIFEST.replace("program/", "../outside");
        assert!(parse_app_manifest(&unsafe_source, "tic-tac-toe").is_err());
    }

    #[test]
    fn rejects_blank_name_and_version() {
        let blank_name = MANIFEST.replace("name = \"Tic Tac Toe\"", "name = \"  \"");
        assert!(parse_app_manifest(&blank_name, "tic-tac-toe").is_err());
        let blank_version = MANIFEST.replace("version = \"0.1.0\"", "version = \"\"");
        assert!(parse_app_manifest(&blank_version, "tic-tac-toe").is_err());
    }

    const CLI_MANIFEST: &str = r#"
[app]
id = "tic-tac-toe"
name = "Tic Tac Toe"
version = "0.1.0"

[interfaces.cli]
commands = ["play"]
"#;

    #[test]
    fn cli_interface_must_offer_a_real_command() {
        // A valid CLI-only manifest parses.
        assert!(parse_app_manifest(CLI_MANIFEST, "tic-tac-toe").is_ok());
        // Zero commands do not satisfy the at-least-one-interface rule.
        let no_commands = CLI_MANIFEST.replace("commands = [\"play\"]", "commands = []");
        assert!(parse_app_manifest(&no_commands, "tic-tac-toe").is_err());
        // Blank command names are rejected.
        let blank_command =
            CLI_MANIFEST.replace("commands = [\"play\"]", "commands = [\"play\", \"  \"]");
        assert!(parse_app_manifest(&blank_command, "tic-tac-toe").is_err());
    }

    #[test]
    fn rejects_duplicate_and_padded_cli_commands() {
        // Exact duplicate commands are rejected, naming the field.
        let duplicate =
            CLI_MANIFEST.replace("commands = [\"play\"]", "commands = [\"play\", \"play\"]");
        let error = parse_app_manifest(&duplicate, "tic-tac-toe").unwrap_err();
        assert!(
            error.to_string().contains("interfaces.cli.commands"),
            "duplicate error names the field: {error:#}"
        );
        // A whitespace-padded entry cannot evade the duplicate gate.
        let padded_duplicate =
            CLI_MANIFEST.replace("commands = [\"play\"]", "commands = [\"play\", \" play \"]");
        let error = parse_app_manifest(&padded_duplicate, "tic-tac-toe").unwrap_err();
        assert!(
            error.to_string().contains("interfaces.cli.commands"),
            "padded-duplicate error names the field: {error:#}"
        );
        // A lone padded entry is rejected rather than stored verbatim.
        let padded = CLI_MANIFEST.replace("commands = [\"play\"]", "commands = [\" play \"]");
        assert!(parse_app_manifest(&padded, "tic-tac-toe").is_err());
    }

    #[test]
    fn minimal_manifest_never_invents_capability_requests() {
        let minimal = parse_app_manifest(MANIFEST, "tic-tac-toe").unwrap();
        assert!(minimal.capabilities.is_none());

        let source = format!("{MANIFEST}\n[capabilities]\nrequest = []\n");
        let explicit_empty = parse_app_manifest(&source, "tic-tac-toe").unwrap();
        assert!(
            explicit_empty
                .capabilities
                .as_ref()
                .unwrap()
                .request
                .is_empty()
        );

        let encoded = toml::to_string(&explicit_empty).unwrap();
        assert_eq!(
            parse_app_manifest(&encoded, "tic-tac-toe").unwrap(),
            explicit_empty
        );
    }

    #[test]
    fn rejects_padded_capability_requests() {
        // A padded duplicate cannot evade the #4082 duplicate gate.
        let padded_duplicate =
            format!("{MANIFEST}\n[capabilities]\nrequest = [\"store.read\", \" store.read \"]\n");
        let error = parse_app_manifest(&padded_duplicate, "tic-tac-toe").unwrap_err();
        assert!(
            error.to_string().contains("capabilities.request"),
            "padded-duplicate error names the field: {error:#}"
        );
        // A lone padded entry is rejected rather than stored untrimmed.
        let padded = format!("{MANIFEST}\n[capabilities]\nrequest = [\" store.read \"]\n");
        assert!(parse_app_manifest(&padded, "tic-tac-toe").is_err());
        // The unpadded baseline still parses.
        let valid = format!("{MANIFEST}\n[capabilities]\nrequest = [\"store.read\"]\n");
        assert!(parse_app_manifest(&valid, "tic-tac-toe").is_ok());
    }

    #[test]
    fn rejects_blank_and_duplicate_capability_requests() {
        // Duplicate rule: duplicates are REJECTED, not deduplicated — a
        // repeated request entry is an authoring mistake the gate names.
        let valid = format!("{MANIFEST}\n[capabilities]\nrequest = [\"store.read\"]\n");
        assert!(parse_app_manifest(&valid, "tic-tac-toe").is_ok());
        let blank = format!("{MANIFEST}\n[capabilities]\nrequest = [\"\", \"store.read\"]\n");
        assert!(parse_app_manifest(&blank, "tic-tac-toe").is_err());
        let duplicate =
            format!("{MANIFEST}\n[capabilities]\nrequest = [\"store.read\", \"store.read\"]\n");
        assert!(parse_app_manifest(&duplicate, "tic-tac-toe").is_err());
    }

    #[test]
    fn rejects_blank_duplicate_and_padded_resource_files() {
        for files in [
            r#"["", "assets/**"]"#,
            r#"["  ", "assets/**"]"#,
            r#"["assets/**", "assets/**"]"#,
            r#"["assets/**", " assets/**"]"#,
        ] {
            let source = format!("{MANIFEST}\n[resources]\nfiles = {files}\n");
            let error = parse_app_manifest(&source, "tic-tac-toe").unwrap_err();
            assert!(
                error.to_string().contains("resources.files"),
                "resource-file validation error names the field: {error:#}"
            );
        }
    }

    #[test]
    fn rejects_unconfined_resource_files() {
        // Folder confinement (#4059): [resources].files entries are paths
        // the pack step will read, so absolute paths, parent traversal
        // anywhere in the entry, and dot paths are rejected with an error
        // naming the offending entry.
        for entry in [
            "/etc/passwd",
            "../../etc/passwd",
            "../secret",
            "a/../../b",
            ".",
            "./assets",
            "a/./b",
            "",
        ] {
            let source = format!("{MANIFEST}\n[resources]\nfiles = [\"{entry}\"]\n");
            let error = parse_app_manifest(&source, "tic-tac-toe").unwrap_err();
            let message = error.to_string();
            assert!(
                message.contains("resources.files") && message.contains(entry),
                "rejection of {entry:?} names the field and the entry: {message}"
            );
        }
        // Confined entries — plain files, nested paths, and the design's
        // glob shapes — stay accepted.
        for entry in ["assets/logo.png", "web/templates/index.html", "assets/**"] {
            let source = format!("{MANIFEST}\n[resources]\nfiles = [\"{entry}\"]\n");
            assert!(
                parse_app_manifest(&source, "tic-tac-toe").is_ok(),
                "confined entry {entry:?} is accepted"
            );
        }
    }

    #[test]
    fn accepts_design_resource_files_and_empty_optional_list() {
        let design_example =
            format!("{MANIFEST}\n[resources]\nfiles = [\"assets/**\", \"web/templates/**\"]\n");
        assert!(parse_app_manifest(&design_example, "tic-tac-toe").is_ok());

        // The resources section is optional, and an explicitly empty files
        // list remains legal.
        let empty = format!("{MANIFEST}\n[resources]\nfiles = []\n");
        assert!(parse_app_manifest(&empty, "tic-tac-toe").is_ok());
    }

    #[test]
    fn module_hash_must_be_bounded_plain_hex() {
        let with_hash = |hash: &str| {
            MANIFEST.replace(
                "source = \"program/\"",
                &format!("module_hash = \"{hash}\""),
            )
        };
        // Non-hex text is not a hash.
        assert!(parse_app_manifest(&with_hash("not-a-hash"), "tic-tac-toe").is_err());
        // Empty and over-64-digit hashes are rejected (world-apply rule).
        assert!(parse_app_manifest(&with_hash(""), "tic-tac-toe").is_err());
        assert!(parse_app_manifest(&with_hash(&"a".repeat(65)), "tic-tac-toe").is_err());
        // A 64-digit hex hash is accepted.
        assert!(parse_app_manifest(&with_hash(&"a".repeat(64)), "tic-tac-toe").is_ok());
        assert!(parse_app_manifest(&with_hash("0123456789abcdef"), "tic-tac-toe").is_ok());
    }

    #[test]
    fn discovery_reports_missing_root() {
        let parent = tempfile::tempdir().unwrap();
        let missing_root = parent.path().join("missing-apps-root");

        let discovery = discover_apps(&missing_root);

        assert_eq!(discovery.apps, [] as [DiscoveredApp; 0]);
        assert_eq!(discovery.errors.len(), 1);
        assert!(discovery.errors[0].contains(&missing_root.display().to_string()));
    }

    #[test]
    fn discovery_reports_bad_app_and_keeps_valid_app() {
        let root = tempfile::tempdir().unwrap();
        let valid = root.path().join("tic-tac-toe");
        let invalid = root.path().join("mismatched");
        fs::create_dir_all(&valid).unwrap();
        fs::create_dir_all(&invalid).unwrap();
        fs::create_dir_all(valid.join("program")).unwrap();
        fs::write(valid.join("app.toml"), MANIFEST).unwrap();
        fs::write(invalid.join("app.toml"), MANIFEST).unwrap();

        let discovery = discover_apps(root.path());
        assert_eq!(discovery.apps.len(), 1);
        assert_eq!(discovery.apps[0].manifest.app.id, "tic-tac-toe");
        assert_eq!(discovery.errors.len(), 1);
        assert!(discovery.errors[0].contains("does not match folder name"));
    }

    #[test]
    fn discovery_rejects_app_whose_program_source_is_missing() {
        let root = tempfile::tempdir().unwrap();
        let ghost = root.path().join("tic-tac-toe");
        fs::create_dir_all(&ghost).unwrap();
        fs::write(ghost.join("app.toml"), MANIFEST).unwrap();

        let discovery = discover_apps(root.path());
        assert_eq!(discovery.apps.len(), 0);
        assert_eq!(discovery.errors.len(), 1);
        assert!(discovery.errors[0].contains("program.source"));
        assert!(discovery.errors[0].contains("program/"));
        assert!(discovery.errors[0].contains("does not exist"));
    }
    #[cfg(unix)]
    #[test]
    fn discovery_rejects_symlinked_app_folder_pointing_outside_root() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let external_app = outside.path().join("tic-tac-toe");
        fs::create_dir_all(external_app.join("program")).unwrap();
        fs::write(external_app.join("app.toml"), MANIFEST).unwrap();
        symlink(&external_app, root.path().join("tic-tac-toe")).unwrap();

        let discovery = discover_apps(root.path());

        assert!(
            discovery.apps.is_empty(),
            "outside symlink must not register: {:?}",
            discovery.apps
        );
        assert_eq!(discovery.errors.len(), 1);
        assert!(
            discovery.errors[0].contains("tic-tac-toe"),
            "error names the app folder: {}",
            discovery.errors[0]
        );
        assert!(
            discovery.errors[0].contains("outside the apps root"),
            "error names the containment rule: {}",
            discovery.errors[0]
        );
    }

    #[cfg(unix)]
    proptest::proptest! {
        #[test]
        fn discovery_manifest_containment_isolates_apps(
            target_location in 0u8..3,
            suffix in "[a-z]{1,12}",
        ) {
            use std::os::unix::fs::symlink;
            // Oracle: design_id2028 §5.3–4. A manifest must resolve
            // inside its own app folder (not merely inside apps/), and
            // rejecting it must not affect another valid app.
            let root = tempfile::tempdir().unwrap();
            let outside = tempfile::tempdir().unwrap();
            let candidate = root.path().join("a-candidate");
            let sibling = root.path().join("storage");
            fs::create_dir_all(&candidate).unwrap();
            fs::create_dir_all(&sibling).unwrap();
            let target_dir: &Path = match target_location {
                0 => &candidate,
                1 => &sibling,
                _ => outside.path(),
            };
            let target = target_dir.join(format!("manifest-{suffix}.toml"));
            fs::write(&target, CLI_MANIFEST.replace("tic-tac-toe", "a-candidate")).unwrap();
            symlink(&target, candidate.join("app.toml")).unwrap();
            write_discoverable_app(
                root.path(),
                "z-valid",
                &CLI_MANIFEST.replace("tic-tac-toe", "z-valid"),
            );

            let discovery = discover_apps(root.path());
            let ids: Vec<_> = discovery.apps.iter()
                .map(|app| app.manifest.app.id.as_str()).collect();
            if target_location == 0 {
                proptest::prop_assert_eq!(ids, vec!["a-candidate", "z-valid"]);
                proptest::prop_assert!(discovery.errors.is_empty());
            } else {
                proptest::prop_assert_eq!(ids, vec!["z-valid"]);
                proptest::prop_assert_eq!(discovery.errors.len(), 1);
                proptest::prop_assert!(discovery.errors[0].contains("a-candidate/app.toml"));
                proptest::prop_assert!(discovery.errors[0].contains("outside the app folder"));
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn discovery_registers_symlinked_app_folder_resolving_inside_root() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        // The real app is nested under the root but is not an immediate
        // child, so the only discovery path to it is through the symlink.
        let stored = root.path().join("stored").join("tic-tac-toe");
        fs::create_dir_all(stored.join("program")).unwrap();
        fs::write(stored.join("app.toml"), MANIFEST).unwrap();
        symlink(&stored, root.path().join("tic-tac-toe")).unwrap();

        let discovery = discover_apps(root.path());

        assert_eq!(
            discovery.errors.len(),
            0,
            "in-root symlink errors: {:?}",
            discovery.errors
        );
        assert_eq!(discovery.apps.len(), 1);
        assert_eq!(discovery.apps[0].manifest.app.id, "tic-tac-toe");
    }

    #[test]
    fn only_explicit_roc_world_only_apps_can_omit_interfaces() {
        let source = r#"
[app]
id = "plain-world"
name = "Plain World"
version = "1"

[program]
kind = "roc-world"
source = "program"

[platforms]
supported = ["roc-world"]
"#;
        let manifest = parse_app_manifest(source, "plain-world").expect("world-only app");
        assert_eq!(manifest.interfaces, Interfaces::default());
        for malformed in [
            source.replace(
                "supported = [\"roc-world\"]",
                "supported = [\"roc-world\", \"roc-web-wasm\"]",
            ),
            source.replace("supported = [\"roc-world\"]", "supported = []"),
            source.replace("kind = \"roc-world\"", "kind = \"some-other-program\""),
            format!("{source}wasm_bundle = \"web/app.wasm\"\n"),
        ] {
            let error = parse_app_manifest(&malformed, "plain-world").unwrap_err();
            assert!(
                error.to_string().contains("section is required"),
                "{error:#}"
            );
        }
    }

    #[test]
    fn all_checked_in_apps_manifests_are_valid() {
        let apps_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("apps");
        let discovery = discover_apps(&apps_root);
        assert!(
            discovery.errors.is_empty(),
            "checked-in app manifest errors: {:?}",
            discovery.errors
        );
        assert!(
            discovery.apps.len() >= 41,
            "expected at least 41 discovered apps, got {}",
            discovery.apps.len()
        );
        let layout = discovery
            .apps
            .iter()
            .find(|a| a.manifest.app.id == "layout")
            .expect("layout app discovered");
        assert_eq!(layout.manifest.app.purity.as_deref(), Some("pure"));
        assert_eq!(
            layout.manifest.app.default_composition_mode.as_deref(),
            Some("embed")
        );
        // Every discovered packaged app converts cleanly to a validated WorldPreflightManifest.
        for app in &discovery.apps {
            let release = format!("app:{}:{}", app.manifest.app.id, app.manifest.app.version);
            let preflight = app
                .manifest
                .to_preflight_manifest(release, None, None)
                .expect("checked-in app converts to WorldPreflightManifest");
            preflight.verify_digest().unwrap();
        }
    }

    #[test]
    fn parses_capabilities_expr_specializations_and_purity_sections_and_builds_preflight() {
        let source = r#"
[app]
id = "demo-app"
name = "Demo App"
version = "0.2.0"
purity = "impure"
default_composition_mode = "embed"

[interfaces.cli]
commands = ["demo-app"]

[platforms]
supported = ["roc-world", "roc-gemini", "roc-html"]
default_surface = "semantic"
purity = "impure"

[capabilities]
request = ["store.read"]

[capabilities.expr]
schema_version = 1

[capabilities.expr.required]
op = "all_of"
items = [
    { cap = "Ui" },
    { cap = "time.tick", params = { min_interval_ms = 250 } },
]

[[capabilities.expr.optional]]
id = "chat"
degrade_note = "Chat disabled on read-only surfaces"
expr = { cap = "chat.say" }

[purity]
level = "journal_pure"
composition_mode = "embed"
max_envelope_level = "fetch_impure"

[specializations]
schema_version = 1
portable_core = "semantic/1"
default_equivalence = "identical-rules"

[[specializations.entries]]
id = "gemini-view"
platform = "roc-gemini"
kind = "gemini-client-cert"
divergence = "cosmetic-only"
summary = "Renders compact Gemtext headings"
affects_other_platforms = false
other_platform_behavior = "Standard semantic/1 headings"
requires_capabilities = ["Ui"]
"#;
        let parsed = parse_app_manifest(source, "demo-app").unwrap();
        assert_eq!(parsed.resolved_purity_level(), PurityLevel::L3JournalPure);
        assert!(parsed.specializations.is_some());
        let preflight = parsed
            .to_preflight_manifest("release:demo-app@0.2.0", None, None)
            .unwrap();
        assert_eq!(preflight.world_id, "demo-app");
        assert_eq!(preflight.purity_level, PurityLevel::L3JournalPure);
        assert!(preflight.verify_digest().is_ok());
    }

    #[test]
    fn m_s9_rejects_purity_contradictions_and_unregistered_expr_caps() {
        // 1. [purity].level = "journal_pure" contradicts platforms.purity = "pure"
        let plat_mismatch = r#"
[app]
id = "bad-plat"
name = "Bad"
version = "0.1.0"
[interfaces.cli]
commands = ["bad"]
[platforms]
supported = ["roc-world"]
purity = "pure"
[purity]
level = "journal_pure"
"#;
        assert!(parse_app_manifest(plat_mismatch, "bad-plat").is_err());

        // 2. [purity].level = "pure" contradicts [capabilities.expr] requiring time.now (L3)
        let expr_mismatch = r#"
[app]
id = "bad-expr"
name = "Bad Expr"
version = "0.1.0"
[interfaces.cli]
commands = ["bad"]
[capabilities.expr]
schema_version = 1
required = { cap = "time.now" }
[purity]
level = "pure"
"#;
        assert!(parse_app_manifest(expr_mismatch, "bad-expr").is_err());

        // 3. [purity].max_envelope_level < [purity].level fails closed
        let env_mismatch = r#"
[app]
id = "bad-env"
name = "Bad Env"
version = "0.1.0"
[interfaces.cli]
commands = ["bad"]
[purity]
level = "fetch_impure"
max_envelope_level = "pure"
"#;
        assert!(parse_app_manifest(env_mismatch, "bad-env").is_err());

        // 4. [purity].composition_mode contradicts app.default_composition_mode
        let mode_mismatch = r#"
[app]
id = "bad-mode"
name = "Bad Mode"
version = "0.1.0"
default_composition_mode = "embed"
[interfaces.cli]
commands = ["bad"]
[purity]
level = "pure"
composition_mode = "integrate"
"#;
        assert!(parse_app_manifest(mode_mismatch, "bad-mode").is_err());

        // 5. Wildcard / unknown / RegistryProbe in [capabilities.expr] rejected fail-closed
        for bad_cap in ["*", "<unknown>", "RegistryProbe", "not.a.real.cap"] {
            let src = format!(
                r#"
[app]
id = "bad-cap"
name = "Bad Cap"
version = "0.1.0"
[interfaces.cli]
commands = ["bad"]
[capabilities.expr]
schema_version = 1
required = {{ cap = "{bad_cap}" }}
"#
            );
            assert!(
                parse_app_manifest(&src, "bad-cap").is_err(),
                "expected `{bad_cap}` to be rejected in [capabilities.expr]"
            );
        }

        // 6. Unknown field inside [purity] fails closed via deny_unknown_fields
        let unknown_field = r#"
[app]
id = "bad-field"
name = "Bad Field"
version = "0.1.0"
[interfaces.cli]
commands = ["bad"]
[purity]
level = "pure"
extra = true
"#;
        assert!(parse_app_manifest(unknown_field, "bad-field").is_err());

        // 7. app.purity = "impure" contradicts [purity].level = "pure"
        let app_purity_mismatch = r#"
[app]
id = "bad-app-purity"
name = "Bad App Purity"
version = "0.1.0"
purity = "impure"
[interfaces.cli]
commands = ["bad"]
[purity]
level = "pure"
"#;
        assert!(parse_app_manifest(app_purity_mismatch, "bad-app-purity").is_err());

        // 8. Legacy app.purity = "pure" or platforms.purity = "pure" + impure [capabilities.expr] without [purity]
        let legacy_app_pure_expr_impure = r#"
[app]
id = "bad-legacy-app"
name = "Bad Legacy App"
version = "0.1.0"
purity = "pure"
[interfaces.cli]
commands = ["bad"]
[capabilities.expr]
schema_version = 1
required = { cap = "http.fetch" }
"#;
        assert!(parse_app_manifest(legacy_app_pure_expr_impure, "bad-legacy-app").is_err());

        let legacy_plat_pure_expr_impure = r#"
[app]
id = "bad-legacy-plat"
name = "Bad Legacy Plat"
version = "0.1.0"
[interfaces.cli]
commands = ["bad"]
[platforms]
supported = ["roc-world"]
purity = "pure"
[capabilities.expr]
schema_version = 1
required = { cap = "http.fetch" }
"#;
        assert!(parse_app_manifest(legacy_plat_pure_expr_impure, "bad-legacy-plat").is_err());

        // 9. Disallowed / unregistered caps inside [[capabilities.expr.optional]] rejected fail-closed
        for bad_cap in ["*", "<unknown>", "RegistryProbe", "not.a.real.cap"] {
            let src = format!(
                r#"
[app]
id = "bad-opt-cap"
name = "Bad Opt Cap"
version = "0.1.0"
[interfaces.cli]
commands = ["bad"]
[capabilities.expr]
schema_version = 1
required = {{ cap = "Ui" }}
[[capabilities.expr.optional]]
id = "opt-bad"
expr = {{ cap = "{bad_cap}" }}
"#
            );
            assert!(
                parse_app_manifest(&src, "bad-opt-cap").is_err(),
                "expected `{bad_cap}` to be rejected in [[capabilities.expr.optional]]"
            );
        }

        // 10. Legacy manifest omitting [purity], [capabilities.expr], app.purity, platforms.purity
        //     but listing registered impure cap in [capabilities].request derives L5FetchImpure
        let legacy_impure_req = r#"
[app]
id = "legacy-fetch"
name = "Legacy Fetch"
version = "0.1.0"
[interfaces.cli]
commands = ["fetch"]
[capabilities]
request = ["http.fetch"]
"#;
        let parsed = parse_app_manifest(legacy_impure_req, "legacy-fetch").unwrap();
        assert_eq!(parsed.resolved_purity_level(), PurityLevel::L5FetchImpure);
        let preflight = parsed
            .to_preflight_manifest("release:legacy-fetch@0.1.0", None, None)
            .unwrap();
        assert_eq!(preflight.purity_level, PurityLevel::L5FetchImpure);
    }

    #[test]
    fn app_genres_absent_fields_accepted_and_omitted_on_serialize() {
        // oracle: backward compatibility requires omitting primary_genre/genres to parse
        // cleanly as None/empty and serialize without emitting those keys.
        let parsed = parse_app_manifest(MANIFEST, "tic-tac-toe").unwrap();
        assert_eq!(parsed.app.primary_genre, None);
        assert!(parsed.app.genres.is_empty());
        let serialized = toml::to_string(&parsed).unwrap();
        assert!(!serialized.contains("primary_genre"));
        assert!(!serialized.contains("genres"));
    }

    #[test]
    fn app_genres_valid_combinations_accepted() {
        // oracle: primary_genre alone, genres alone, matching primary_genre == genres[0],
        // 32-byte slug boundary, and 8 unique genres boundary must all parse successfully.
        let pg_only = r#"
[app]
id = "genre-app"
name = "Genre App"
version = "0.1.0"
primary_genre = "arcade"
[interfaces.cli]
commands = ["play"]
"#;
        let parsed = parse_app_manifest(pg_only, "genre-app").unwrap();
        assert_eq!(parsed.app.primary_genre.as_deref(), Some("arcade"));
        assert!(parsed.app.genres.is_empty());

        let genres_only = r#"
[app]
id = "genre-app"
name = "Genre App"
version = "0.1.0"
genres = ["arcade", "puzzle-2d"]
[interfaces.cli]
commands = ["play"]
"#;
        let parsed = parse_app_manifest(genres_only, "genre-app").unwrap();
        assert_eq!(parsed.app.primary_genre, None);
        assert_eq!(parsed.app.genres, vec!["arcade", "puzzle-2d"]);

        let slug_32 = "a".repeat(32);
        let matching_and_max = format!(
            r#"
[app]
id = "genre-app"
name = "Genre App"
version = "0.1.0"
primary_genre = "{slug_32}"
genres = ["{slug_32}", "g2", "g3", "g4", "g5", "g6", "g7", "g8"]
[interfaces.cli]
commands = ["play"]
"#
        );
        let parsed = parse_app_manifest(&matching_and_max, "genre-app").unwrap();
        assert_eq!(parsed.app.primary_genre.as_deref(), Some(slug_32.as_str()));
        assert_eq!(parsed.app.genres.len(), 8);
        assert_eq!(parsed.app.genres[0], slug_32);
    }

    #[test]
    fn app_genres_invalid_values_rejected() {
        // oracle: slugs outside ^[a-z0-9]+(?:-[a-z0-9]+)*$ or >32 bytes, duplicate entries,
        // >8 entries, and primary_genre != genres[0] must all be rejected by parse_app_manifest.
        let slug_33 = "a".repeat(33);
        let invalid_slugs = [
            "",
            "Arcade",
            "card game",
            "card_game",
            "-arcade",
            "arcade-",
            "arcade--retro",
            "café",
            slug_33.as_str(),
        ];
        for bad in invalid_slugs {
            let pg_src = format!(
                r#"
[app]
id = "genre-app"
name = "Genre App"
version = "0.1.0"
primary_genre = "{bad}"
[interfaces.cli]
commands = ["play"]
"#
            );
            assert!(
                parse_app_manifest(&pg_src, "genre-app").is_err(),
                "expected invalid primary_genre {bad:?} to be rejected"
            );

            let list_src = format!(
                r#"
[app]
id = "genre-app"
name = "Genre App"
version = "0.1.0"
genres = ["{bad}"]
[interfaces.cli]
commands = ["play"]
"#
            );
            assert!(
                parse_app_manifest(&list_src, "genre-app").is_err(),
                "expected invalid genres entry {bad:?} to be rejected"
            );
        }

        let dup_src = r#"
[app]
id = "genre-app"
name = "Genre App"
version = "0.1.0"
genres = ["arcade", "puzzle", "arcade"]
[interfaces.cli]
commands = ["play"]
"#;
        assert!(parse_app_manifest(dup_src, "genre-app").is_err());

        let too_many_src = r#"
[app]
id = "genre-app"
name = "Genre App"
version = "0.1.0"
genres = ["g1", "g2", "g3", "g4", "g5", "g6", "g7", "g8", "g9"]
[interfaces.cli]
commands = ["play"]
"#;
        assert!(parse_app_manifest(too_many_src, "genre-app").is_err());

        let mismatch_src = r#"
[app]
id = "genre-app"
name = "Genre App"
version = "0.1.0"
primary_genre = "arcade"
genres = ["puzzle", "arcade"]
[interfaces.cli]
commands = ["play"]
"#;
        assert!(parse_app_manifest(mismatch_src, "genre-app").is_err());
    }

    proptest! {
        #[test]
        fn prop_genre_slug_matches_segment_oracle(s in "[a-zA-Z0-9 _-]{0,40}") {
            // oracle: s is valid iff 1 <= s.len() <= 32 and splitting on '-' yields non-empty
            // segments containing only ASCII lowercase letters or digits.
            let expected = (1..=32).contains(&s.len())
                && s.split('-').all(|seg| {
                    !seg.is_empty()
                        && seg
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                });
            prop_assert_eq!(is_valid_genre_slug(&s), expected);
        }
    }
}
