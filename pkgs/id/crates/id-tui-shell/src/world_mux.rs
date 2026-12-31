//! Live concurrent `WorldHub` child WASM pane multiplexer for the TUI Default View.
//!
//! Bridges [`crate::default_view::DefaultViewState`] with an in-process
//! `WorldHub`, recursive `id_core::layout::LayoutNode` split-tree workspaces,
//! `id::app_manifest::discover_apps` catalog discovery, `id_caps::composition_purity`
//! `Embed` containment checks, and Tier 0–3 layout introspection redaction.
//!
//! Every live child pane retains its `WorldLease` and `JoinCapability` across
//! layout preset switches, page switches (`'1'`..`'5'`), background/foreground
//! transitions, and terminal breakpoint resizes (`restart_count == 0`).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex, PoisonError};

use anyhow::{Context as _, anyhow, bail};
use id::app_manifest::discover_apps;
use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, CompositionOutcome, CrossBoundaryRefusal,
    check_cross_boundary_call, evaluate,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_limits::MAX_WORLD_MODULE_BYTES;
use id_core::layout::{
    EmbedMode, IntrospectionTier, IntrospectionView, LayoutError, LayoutNode, MAX_DEPTH,
    Rect as LayoutRect, ResolvedSlot, SessionDescriptor, SessionStatus, SplitDir, collect_slots,
    inspect_sessions, preset, preset_single, solve,
};
use id_core::world_presentation::{
    MAX_SCREEN_HEIGHT, MAX_SCREEN_WIDTH, MAX_SEMANTIC_BYTES, WorldSurface, parse_surface,
};
use id_worlds::world::{JoinCapability, WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id_worlds::world_hub::{
    HubLimits, OpenFuture, WorldHub, WorldLease, WorldOpener, validate_world_name,
};
use id_worlds::world_native::graph_services::OwnedGraphHostServices;
use id_worlds::world_session::{WorldService, module_hash};
use iroh_blobs::api::Store;
use iroh_blobs::store::mem::MemStore;
use ratatui::layout::{Constraint, Layout, Rect};

use crate::default_view::{
    DefaultLiveSession, DefaultViewAction, DefaultViewPage, DefaultViewState, compute_areas,
};
use crate::keys::Key;
use crate::present::escape_free;

mod draw;
mod tree;

use draw::*;
pub use draw::{draw_default_view_with_mux, draw_three_pane, render_screen_surface};
use tree::*;

/// Ordered presets cycled by `'p'` in shell navigation mode.
pub const PRESET_CYCLE: &[&str] = &["single", "split_h", "split_v", "quarters", "1m3", "2m3"];

const DEFAULT_ADMIN_TOKEN: &str = "id-tui-shell-local-mux-admin";
const EXPLORER_SIDEBAR_COLS: u16 = 24;
const MIN_SIDEBAR_WORKSPACE_WIDTH: u16 = 36;
const TEXT_MODE_MAX_LINES_PER_PANE: usize = 10;
const MAX_WORLD_SLUG_BYTES: usize = 36;
const DEFAULT_WASM_SEED: u64 = 7;

/// Share Explorer/workspace geometry between terminal painting and guest sizing.
/// At narrow widths, keep one catalogue row above the workspace if both can be
/// legible. Very short panes retain the full workspace.
fn explorer_regions(inner: Rect, open: bool) -> (Option<Rect>, Rect) {
    // A catalogue needs one row between its borders, and a selection/purity
    // prefix plus one name cell between its side borders.
    if !open || inner.width < 9 || inner.height < 3 {
        return (None, inner);
    }
    if inner.width >= MIN_SIDEBAR_WORKSPACE_WIDTH {
        let [catalogue, workspace] = Layout::horizontal([
            Constraint::Length(EXPLORER_SIDEBAR_COLS),
            Constraint::Fill(1),
        ])
        .areas(inner);
        (Some(catalogue), workspace)
    } else if inner.height >= 7 {
        let [catalogue, workspace] =
            Layout::vertical([Constraint::Length(3), Constraint::Fill(1)]).areas(inner);
        (Some(catalogue), workspace)
    } else {
        (None, inner)
    }
}

/// Minimum width at which tree, list, and detail panes are all legible
/// side by side (#26048). Below it only the focused pane is drawn.
pub const THREE_PANE_MIN_WIDTH: u16 = 72;

/// Focused pane of the three-pane world-mux layout (#26048). Tab cycles
/// Tree -> List -> Detail -> Tree; BackTab cycles the reverse.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThreePaneFocus {
    #[default]
    Tree,
    List,
    Detail,
}

impl ThreePaneFocus {
    /// Next pane in Tab order, wrapping from Detail back to Tree.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Tree => Self::List,
            Self::List => Self::Detail,
            Self::Detail => Self::Tree,
        }
    }

    /// Previous pane in BackTab order, wrapping from Tree to Detail.
    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::Tree => Self::Detail,
            Self::List => Self::Tree,
            Self::Detail => Self::List,
        }
    }

    /// Border title for this pane.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Tree => " Tree ",
            Self::List => " List ",
            Self::Detail => " Detail ",
        }
    }

    const fn index(self) -> usize {
        match self {
            Self::Tree => 0,
            Self::List => 1,
            Self::Detail => 2,
        }
    }
}

/// Geometry for the three-pane layout (#26048): `[tree, list, detail]`
/// regions. At or above [`THREE_PANE_MIN_WIDTH`] (and at least three rows
/// tall, so borders leave a content row) all three panes share the width;
/// below that the layout collapses to the single focused pane filling
/// `inner`, so focus is never drawn off-screen.
#[must_use]
pub fn three_pane_regions(inner: Rect, focus: ThreePaneFocus) -> [Option<Rect>; 3] {
    if inner.width < THREE_PANE_MIN_WIDTH || inner.height < 3 {
        let mut regions = [None, None, None];
        if inner.width > 0 && inner.height > 0 {
            regions[focus.index()] = Some(inner);
        }
        return regions;
    }
    let [tree, list, detail] = Layout::horizontal([
        Constraint::Length(EXPLORER_SIDEBAR_COLS),
        Constraint::Percentage(35),
        Constraint::Fill(1),
    ])
    .areas(inner);
    [Some(tree), Some(list), Some(detail)]
}

/// Sanitize an arbitrary `app_id` into a lowercase ASCII slug valid inside
/// `pane-<slug>-<seq>` for `WorldHub::validate_world_name`.
#[must_use]
pub fn sanitize_world_slug(app_id: &str) -> String {
    let mut slug = String::with_capacity(app_id.len().min(MAX_WORLD_SLUG_BYTES));
    let mut last_dash = false;
    for ch in app_id.chars() {
        if slug.len() >= MAX_WORLD_SLUG_BYTES {
            break;
        }
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' {
            slug.push(ch);
            last_dash = false;
        } else if ch.is_ascii_uppercase() {
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !slug.is_empty() && !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        "app".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn allocate_world_name(app_id: &str, num: u64) -> anyhow::Result<String> {
    let name = format!("pane-{}-{num}", sanitize_world_slug(app_id));
    validate_world_name(&name)?;
    Ok(name)
}

fn sanitize_lines(text: &str) -> Vec<String> {
    text.lines().map(escape_free).collect()
}

fn rect_inner_vp(rect: LayoutRect) -> (u16, u16) {
    let w = u16::try_from(rect.width)
        .unwrap_or(u16::MAX)
        .saturating_sub(2)
        .max(1);
    let h = u16::try_from(rect.height)
        .unwrap_or(u16::MAX)
        .saturating_sub(2)
        .max(1);
    ChildPaneSession::clamp_viewport((w, h))
}

const fn embed_to_composition(mode: EmbedMode) -> CompositionMode {
    match mode {
        EmbedMode::Embed => CompositionMode::Embed,
        EmbedMode::Integrate => CompositionMode::Integrate,
    }
}

const fn status_tag(status: SessionStatus) -> &'static str {
    match status {
        SessionStatus::Foreground => "FG",
        SessionStatus::Background => "BG",
        SessionStatus::Faulted => "FLT",
        SessionStatus::Detached => "DET",
        SessionStatus::Destroyed => "END",
    }
}

/// One discovered or in-memory app entry launchable inside the terminal multiplexer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppCatalogEntry {
    /// Kebab-case application identifier (e.g. `"chess"`, `"tic-tac-toe"`).
    pub app_id: String,
    /// Human-readable display name.
    pub name: String,
    /// Short description from `app.toml`.
    pub description: String,
    /// Confined canonical path to `program/<app_id>.wasm` if present on disk.
    pub wasm_path: Option<PathBuf>,
    /// Canonical app directory used to enforce read-time path confinement.
    pub app_dir: Option<PathBuf>,
    /// Optional in-memory WASM bytes (used for deterministic tests or embedded apps).
    pub wasm_bytes: Option<Arc<[u8]>>,
    /// Structural purity declaration (`true` only when explicitly `"pure"` and consistent).
    pub is_pure: bool,
    /// Default composition mode declared by the manifest.
    pub default_mode: EmbedMode,
    /// Deduplicated capability names requested across `[capabilities]` and `[platforms]`.
    pub requested_caps: Vec<String>,
    /// Supported platform IDs declared in `[platforms].supported`.
    pub supported_platforms: Vec<String>,
}

/// Catalog of apps discoverable by the Explorer pane and launchable as WASM panes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppCatalog {
    entries: Vec<AppCatalogEntry>,
    errors: Vec<String>,
}

impl AppCatalog {
    /// Construct an empty app catalog.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            entries: Vec::new(),
            errors: Vec::new(),
        }
    }

    /// Construct a catalog directly from pre-built entries.
    #[must_use]
    pub const fn from_entries(entries: Vec<AppCatalogEntry>) -> Self {
        Self {
            entries,
            errors: Vec::new(),
        }
    }

    /// Discover `roc-world`-compatible apps under `apps_root` via
    /// `id::app_manifest::discover_apps`, enforcing confined canonicalized
    /// `program/<app_id>.wasm` resolution and fail-closed purity classification.
    #[must_use]
    pub fn discover(apps_root: impl AsRef<Path>) -> Self {
        let discovery = discover_apps(apps_root);
        let mut entries = Vec::with_capacity(discovery.apps.len());
        let mut errors = discovery.errors;

        for discovered in discovery.apps {
            let m = discovered.manifest;
            let supports_world = m
                .platforms
                .as_ref()
                .is_none_or(|p| p.supported.iter().any(|id| id == "roc-world"));
            if !supports_world {
                continue;
            }
            let app_id = m.app.id;
            let plat_purity = m.platforms.as_ref().and_then(|p| p.purity.as_deref());
            let mut is_pure =
                resolve_purity(&app_id, m.app.purity.as_deref(), plat_purity, &mut errors);
            let default_mode = match m.app.default_composition_mode.as_deref() {
                Some("integrate") => EmbedMode::Integrate,
                _ => EmbedMode::Embed,
            };
            let requested_caps = collect_requested_caps(
                m.capabilities.as_ref().map(|c| c.request.as_slice()),
                m.platforms.as_ref().map(|p| p.permissions.as_slice()),
            );
            if is_pure && !caps_are_pure(&requested_caps) {
                is_pure = false;
                errors.push(format!(
                    "app `{app_id}`: declares purity `pure` with impure capabilities; failing closed"
                ));
            }
            let supported_platforms = m.platforms.map_or_else(Vec::new, |p| p.supported);
            let (app_dir, wasm_path) =
                resolve_confined_wasm(&discovered.path, &app_id, &mut errors);

            entries.push(AppCatalogEntry {
                app_id,
                name: m.app.name,
                description: m.app.description.unwrap_or_default(),
                wasm_path,
                app_dir,
                wasm_bytes: None,
                is_pure,
                default_mode,
                requested_caps,
                supported_platforms,
            });
        }
        Self { entries, errors }
    }

    /// Register or replace an in-memory WASM app entry (useful for deterministic tests).
    pub fn register_bytes(
        &mut self,
        app_id: impl Into<String>,
        name: impl Into<String>,
        wasm_bytes: impl Into<Arc<[u8]>>,
        is_pure: bool,
    ) {
        self.register_entry(AppCatalogEntry {
            app_id: app_id.into(),
            name: name.into(),
            description: String::new(),
            wasm_path: None,
            app_dir: None,
            wasm_bytes: Some(wasm_bytes.into()),
            is_pure,
            default_mode: EmbedMode::Embed,
            requested_caps: Vec::new(),
            supported_platforms: vec!["roc-world".to_owned()],
        });
    }

    /// Register or replace a full [`AppCatalogEntry`] by `app_id`.
    pub fn register_entry(&mut self, entry: AppCatalogEntry) {
        if let Some(existing) = self.entries.iter_mut().find(|e| e.app_id == entry.app_id) {
            *existing = entry;
        } else {
            self.entries.push(entry);
        }
    }

    /// All catalog entries in deterministic order.
    #[must_use]
    pub fn entries(&self) -> &[AppCatalogEntry] {
        &self.entries
    }

    /// Diagnostic errors collected during discovery or path confinement checks.
    #[must_use]
    pub fn errors(&self) -> &[String] {
        &self.errors
    }

    /// Number of launchable catalog entries.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the catalog has zero entries.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Look up one catalog entry by `app_id`.
    #[must_use]
    pub fn get(&self, app_id: &str) -> Option<&AppCatalogEntry> {
        self.entries.iter().find(|entry| entry.app_id == app_id)
    }

    /// Load and validate WASM bytes for `app_id`, re-checking directory
    /// confinement and `MAX_WORLD_MODULE_BYTES` BEFORE reading into memory.
    ///
    /// # Errors
    ///
    /// Returns an error if `app_id` is unknown, has no confined WASM module,
    /// escapes its app directory via symlink, is empty, or exceeds
    /// `MAX_WORLD_MODULE_BYTES`.
    pub fn load_wasm(&self, app_id: &str) -> anyhow::Result<Vec<u8>> {
        let entry = self
            .get(app_id)
            .ok_or_else(|| anyhow!("unknown catalog app `{app_id}`"))?;
        if let Some(bytes) = &entry.wasm_bytes {
            if bytes.is_empty() || bytes.len() > MAX_WORLD_MODULE_BYTES {
                bail!(
                    "app `{app_id}` WASM size ({} B) outside 1..={MAX_WORLD_MODULE_BYTES}",
                    bytes.len()
                );
            }
            return Ok(bytes.to_vec());
        }
        let path = entry
            .wasm_path
            .as_ref()
            .ok_or_else(|| anyhow!("app `{app_id}` has no confined program WASM binary"))?;
        read_confined_wasm_file(app_id, path, entry.app_dir.as_deref())
    }
}

fn resolve_purity(
    app_id: &str,
    app_purity: Option<&str>,
    platform_purity: Option<&str>,
    errors: &mut Vec<String>,
) -> bool {
    if let (Some(a), Some(p)) = (app_purity, platform_purity)
        && a != p
    {
        errors.push(format!(
            "app `{app_id}`: conflicting purity (`{a}` vs `{p}`); failing closed"
        ));
        return false;
    }
    platform_purity.or(app_purity) == Some("pure")
}

fn collect_requested_caps(caps: Option<&[String]>, perms: Option<&[String]>) -> Vec<String> {
    let mut set = BTreeSet::new();
    for list in [caps, perms].into_iter().flatten() {
        for item in list {
            set.insert(item.clone());
        }
    }
    set.into_iter().collect()
}

fn caps_are_pure(requested_caps: &[String]) -> bool {
    let cap_set: BTreeSet<String> = requested_caps.iter().cloned().collect();
    CapabilityProfile::from_names(&PROVIDER_REGISTRY, &cap_set).is_pure()
}

fn resolve_confined_wasm(
    app_path: &Path,
    app_id: &str,
    errors: &mut Vec<String>,
) -> (Option<PathBuf>, Option<PathBuf>) {
    let Ok(canonical_dir) = fs::canonicalize(app_path) else {
        errors.push(format!("app `{app_id}`: cannot canonicalize app directory"));
        return (None, None);
    };
    let candidate = app_path.join("program").join(format!("{app_id}.wasm"));
    if fs::symlink_metadata(&candidate).is_err() {
        return (Some(canonical_dir), None);
    }
    match fs::canonicalize(&candidate) {
        Ok(wasm) if !wasm.starts_with(&canonical_dir) => {
            errors.push(format!(
                "app `{app_id}`: program WASM escapes app directory confinement"
            ));
            (Some(canonical_dir), None)
        }
        Ok(wasm) if !wasm.is_file() => {
            errors.push(format!(
                "app `{app_id}`: program WASM path is not a regular file"
            ));
            (Some(canonical_dir), None)
        }
        Ok(wasm) => (Some(canonical_dir), Some(wasm)),
        Err(err) => {
            errors.push(format!(
                "app `{app_id}`: cannot resolve program WASM symlink: {err}"
            ));
            (Some(canonical_dir), None)
        }
    }
}

fn open_confined_file(path: &Path) -> std::io::Result<fs::File> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        const LINUX_O_NONBLOCK: i32 = 0o4000;
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(LINUX_O_NONBLOCK)
            .open(path)
    }
    #[cfg(not(target_os = "linux"))]
    {
        fs::File::open(path)
    }
}

fn read_confined_wasm_file(
    app_id: &str,
    path: &Path,
    app_dir: Option<&Path>,
) -> anyhow::Result<Vec<u8>> {
    let Some(dir) = app_dir else {
        bail!("app `{app_id}` disk WASM path missing pinned app directory confinement");
    };
    let canonical_dir = fs::canonicalize(dir)
        .with_context(|| format!("cannot canonicalize app dir for `{app_id}`"))?;
    if canonical_dir != dir {
        bail!("app `{app_id}` app directory changed or escaped confinement");
    }
    let canonical_wasm = fs::canonicalize(path)
        .with_context(|| format!("cannot canonicalize WASM path for `{app_id}`"))?;
    if !canonical_wasm.starts_with(dir) {
        bail!("app `{app_id}` program WASM escapes app directory confinement");
    }
    let pre_meta = fs::symlink_metadata(&canonical_wasm)
        .with_context(|| format!("cannot stat WASM module for `{app_id}`"))?;
    if !pre_meta.is_file() {
        bail!("app `{app_id}` WASM path is not a regular file");
    }
    let file = open_confined_file(&canonical_wasm)
        .with_context(|| format!("cannot open WASM module for `{app_id}`"))?;
    let meta = file
        .metadata()
        .with_context(|| format!("cannot stat WASM module for `{app_id}`"))?;
    let max_bytes = u64::try_from(MAX_WORLD_MODULE_BYTES).unwrap_or(u64::MAX);
    if !meta.is_file() || meta.len() == 0 || meta.len() > max_bytes {
        bail!(
            "app `{app_id}` WASM file invalid or size {} outside 1..={MAX_WORLD_MODULE_BYTES}",
            meta.len()
        );
    }
    let cap = usize::try_from(meta.len())
        .unwrap_or(MAX_WORLD_MODULE_BYTES)
        .min(MAX_WORLD_MODULE_BYTES);
    let mut bytes = Vec::with_capacity(cap);
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .with_context(|| format!("cannot read WASM for `{app_id}`"))?;
    if bytes.is_empty() || bytes.len() > MAX_WORLD_MODULE_BYTES {
        bail!(
            "app `{app_id}` WASM size ({} B) outside 1..={MAX_WORLD_MODULE_BYTES}",
            bytes.len()
        );
    }
    Ok(bytes)
}

#[derive(Debug)]
struct LocalPaneOpener {
    admin_token: String,
    blobs: Store,
    known: StdMutex<BTreeSet<String>>,
    graph_services: Option<Arc<OwnedGraphHostServices>>,
}

impl LocalPaneOpener {
    fn new(admin_token: String) -> Self {
        let graph_services = OwnedGraphHostServices::for_ephemeral_world("tui-root")
            .ok()
            .map(Arc::new);
        Self {
            admin_token,
            blobs: MemStore::new().into(),
            known: StdMutex::new(BTreeSet::new()),
            graph_services,
        }
    }

    fn lock_known(&self) -> std::sync::MutexGuard<'_, BTreeSet<String>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn clear_known(&self) {
        self.lock_known().clear();
    }
}

impl WorldOpener for LocalPaneOpener {
    fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
        Box::pin(async move {
            if !self.lock_known().contains(name) && !create {
                return Ok(None);
            }
            let limits = WorldLimits {
                presentation_bytes: MAX_SEMANTIC_BYTES,
                ..WorldLimits::default()
            };
            let world = WorldHandle::spawn(WorldCore::new(name, limits)?);
            let graph_services = match self.graph_services.as_ref() {
                Some(shared) => Arc::clone(shared),
                None => Arc::new(
                    OwnedGraphHostServices::for_ephemeral_world(name)
                        .with_context(|| format!("initializing graph services for pane `{name}`"))?,
                ),
            };
            world.attach_graph_services(Some(graph_services)).await;
            let service = WorldService::new(world, Some(self.admin_token.clone()))
                .with_blob_store(self.blobs.clone());
            self.lock_known().insert(name.to_owned());
            Ok(Some(service))
        })
    }

    fn exists(&self, name: &str) -> bool {
        self.lock_known().contains(name)
    }

    fn list(&self) -> Vec<String> {
        self.lock_known().iter().cloned().collect()
    }

    fn durable(&self) -> bool {
        false
    }

    fn closed(&self, name: &str) {
        self.lock_known().remove(name);
    }
}

/// Live child WASM pane session backed by an isolated `WorldHub` world.
#[derive(Debug)]
pub struct ChildPaneSession {
    /// Stable session identifier preserved across layout, page, and resize switches.
    pub session_id: String,
    /// Validated `WorldHub` world name backing this pane.
    pub world_name: String,
    /// Catalog application identifier (e.g. `"tic-tac-toe"`, `"chess"`).
    pub app_id: String,
    /// Display title shown in the pane header and `[4:Apps/BG]` tab strip.
    pub title: String,
    /// Currently bound leaf slot identifier (`None` when explicitly backgrounded).
    pub slot_id: Option<String>,
    /// Page identifier hosting this pane (e.g. `"explore_graph"`).
    pub page_id: String,
    /// Foreground/background lifecycle state.
    pub status: SessionStatus,
    /// Composition isolation mode (`EmbedMode::Embed` by default).
    pub mode: EmbedMode,
    /// Structural purity flag derived from the app manifest.
    pub is_pure: bool,
    /// Capability names declared by the app manifest.
    pub requested_caps: Vec<String>,
    /// Forced restart counter (invariant: `0` across layout/page/breakpoint transitions).
    pub restart_count: u64,
    /// Monotonic view refresh count.
    pub tick_count: u64,
    /// Monotonic multiplexer clock step when last active.
    pub last_active_at: u64,
    /// Most recent durable event sequence returned by the world actor.
    pub last_sequence: u64,
    /// Most recent clamped `(width, height)` viewport rendered for this pane.
    pub last_viewport: (u16, u16),
    /// Raw view payload returned by `WorldHandle::view_at`.
    pub last_raw_view: String,
    /// Parsed structured [`WorldSurface`] if the view was a tagged surface.
    pub last_surface: Option<WorldSurface>,
    /// Escape-free projected lines for fast ratatui and text-mode rendering.
    pub last_lines: Vec<String>,
    /// Sanitized diagnostic string if surface parsing or guest view refresh failed.
    pub last_error: Option<String>,
    /// Escalated activity flag surfaced only at Tier 3 (`layout.inspect.background`).
    pub escalated: bool,
    lease: WorldLease,
    capability: JoinCapability,
}

impl ChildPaneSession {
    /// Clamp a requested pane viewport into `WorldPresentation` screen bounds (`1..=120`, `1..=50`).
    #[must_use]
    pub fn clamp_viewport(viewport: (u16, u16)) -> (u16, u16) {
        let max_w = u16::try_from(MAX_SCREEN_WIDTH).unwrap_or(120);
        let max_h = u16::try_from(MAX_SCREEN_HEIGHT).unwrap_or(50);
        (viewport.0.clamp(1, max_w), viewport.1.clamp(1, max_h))
    }

    /// Send bare UTF-8 input bytes (without appending `\n` or `\r`) to the live
    /// WASM guest and immediately refresh the pane's projected surface.
    ///
    /// # Errors
    ///
    /// Returns an error if `WorldHandle::input` or `view_at` fails.
    pub async fn send_input(
        &mut self,
        bytes: Vec<u8>,
        viewport: (u16, u16),
        clock_tick: u64,
    ) -> anyhow::Result<()> {
        let event = self
            .lease
            .service()
            .world()
            .input(self.capability.clone(), bytes)
            .await?;
        self.last_sequence = event.sequence;
        self.refresh_view(viewport, clock_tick).await
    }

    /// Refresh the cached surface and escape-free projected lines at `viewport`
    /// without mutating guest state or advancing the world sequence.
    ///
    /// # Errors
    ///
    /// Returns an error if `WorldHandle::view_at` fails.
    pub async fn refresh_view(
        &mut self,
        viewport: (u16, u16),
        clock_tick: u64,
    ) -> anyhow::Result<()> {
        let (width, height) = Self::clamp_viewport(viewport);
        let raw = self
            .lease
            .service()
            .world()
            .view_at(self.capability.clone(), width, height)
            .await?
            .unwrap_or_default();
        match parse_surface(&raw) {
            Ok(Some(surface)) => {
                self.last_lines = sanitize_lines(&surface.text_projection());
                self.last_surface = Some(surface);
                self.last_error = None;
            }
            Ok(None) => {
                self.last_lines = sanitize_lines(&raw);
                self.last_surface = None;
                self.last_error = None;
            }
            Err(err) => {
                self.last_lines = sanitize_lines(&raw);
                self.last_surface = None;
                self.last_error = Some(escape_free(&err.to_string()));
            }
        }
        self.last_raw_view = raw;
        self.last_viewport = (width, height);
        self.tick_count = self.tick_count.saturating_add(1);
        self.last_active_at = clock_tick;
        Ok(())
    }

    /// Move this pane to `Faulted` after a world fault (design
    /// #21484 crash containment): the slot, rect and lease are kept,
    /// the fault is recorded on `last_error`, and the projected
    /// lines become the host-drawn placeholder (title, fault
    /// reason, fault restarts used, the `Restart` action) — never
    /// drawn by the part itself.
    pub fn mark_faulted(&mut self, error: &str) {
        let reason = escape_free(error);
        self.status = SessionStatus::Faulted;
        self.last_error = Some(reason.clone());
        self.last_surface = None;
        self.last_lines = sanitize_lines(&format!(
            "{}\nfaulted: {reason}\nrestarts: {}\n[Restart]",
            self.title, self.restart_count
        ));
    }

    /// Build a [`SessionDescriptor`] for Tier 0–3 layout introspection redaction.
    #[must_use]
    pub fn to_descriptor(&self, focused: bool, rect: LayoutRect) -> SessionDescriptor {
        SessionDescriptor {
            session_id: self.session_id.clone(),
            app_id: self.app_id.clone(),
            slot_id: self.slot_id.clone(),
            page_id: self.page_id.clone(),
            status: self.status,
            mode: self.mode,
            rect,
            focused,
            is_pure: self.is_pure,
            tick_count: self.tick_count,
            last_active_at: self.last_active_at,
            escalated: self.escalated,
        }
    }

    /// Build a lightweight [`DefaultLiveSession`] summary for [`DefaultViewState`].
    #[must_use]
    pub fn to_summary(&self) -> DefaultLiveSession {
        DefaultLiveSession {
            session_id: self.session_id.clone(),
            slot_id: self
                .slot_id
                .clone()
                .unwrap_or_else(|| "background".to_owned()),
            app_id: self.app_id.clone(),
            counter: self.tick_count,
            restart_count: self.restart_count,
        }
    }

    /// Derive a structural [`CapabilityProfile`] for this pane against `PROVIDER_REGISTRY`.
    #[must_use]
    pub fn capability_profile(&self) -> CapabilityProfile {
        let names: BTreeSet<String> = self.requested_caps.iter().cloned().collect();
        let mut profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &names);
        if !self.is_pure && profile.is_pure() {
            profile.certified = false;
        }
        profile
    }
}

/// Current keyboard routing target for the multiplexed Default View.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum InputTarget {
    /// Keys drive top-level Default View pages, Explorer catalog, and layout controls.
    #[default]
    Shell,
    /// Keys forward directly to the focused child WASM pane until `Key::CtrlG`.
    ChildPane(String),
}

enum LaunchPlacement {
    ExistingSlot(String),
    AutoSplit {
        parent_slot: String,
        dir: SplitDir,
        new_slot: String,
    },
}

/// Coordinator owning an in-process `WorldHub`, an [`AppCatalog`], a recursive
/// [`LayoutNode`] workspace tree, and all live foreground/background WASM panes.
#[derive(Debug)]
pub struct WorldPaneMux {
    hub: WorldHub,
    opener: Arc<LocalPaneOpener>,
    admin_token: String,
    catalog: AppCatalog,
    workspace_tree: LayoutNode,
    active_preset: String,
    explorer_sidebar_open: bool,
    explorer_selected: usize,
    focused_slot_id: Option<String>,
    input_target: InputTarget,
    sessions: BTreeMap<String, ChildPaneSession>,
    session_order: Vec<String>,
    next_session_num: u64,
    next_slot_num: u64,
    clock_tick: u64,
    restarts: u64,
    default_seed: u64,
    last_workspace_rect: LayoutRect,
}

impl WorldPaneMux {
    /// Create a new multiplexer backed by an in-process `WorldHub` and `catalog`.
    #[must_use]
    pub fn new(catalog: AppCatalog) -> Self {
        let admin_token = DEFAULT_ADMIN_TOKEN.to_owned();
        let opener = Arc::new(LocalPaneOpener::new(admin_token.clone()));
        let limits = HubLimits {
            max_open_worlds: 64,
            max_sessions: 128,
            ..HubLimits::default()
        };
        let opener_for_hub = Arc::clone(&opener);
        let hub = WorldHub::new(
            opener_for_hub,
            Some(admin_token.clone()),
            "tui-root",
            limits,
        );
        let mut workspace_tree = preset_single();
        clear_all_leaf_bindings(&mut workspace_tree);
        let focused_slot_id = first_slot_id(&workspace_tree);
        Self {
            hub,
            opener,
            admin_token,
            catalog,
            workspace_tree,
            active_preset: "single".to_owned(),
            explorer_sidebar_open: true,
            explorer_selected: 0,
            focused_slot_id,
            input_target: InputTarget::Shell,
            sessions: BTreeMap::new(),
            session_order: Vec::new(),
            next_session_num: 1,
            next_slot_num: 1,
            clock_tick: 0,
            restarts: 0,
            default_seed: DEFAULT_WASM_SEED,
            last_workspace_rect: LayoutRect::new(0, 0, 120, 36),
        }
    }

    /// Create a new multiplexer discovering apps under `apps_root`.
    #[must_use]
    pub fn discover(apps_root: impl AsRef<Path>) -> Self {
        Self::new(AppCatalog::discover(apps_root))
    }

    /// Override the deterministic seed used for subsequent WASM installations.
    #[must_use]
    pub const fn with_seed(mut self, seed: u64) -> Self {
        self.default_seed = seed;
        self
    }

    /// Borrow the discovered/registered [`AppCatalog`].
    #[must_use]
    pub const fn catalog(&self) -> &AppCatalog {
        &self.catalog
    }

    /// Mutably borrow the [`AppCatalog`].
    #[must_use]
    pub const fn catalog_mut(&mut self) -> &mut AppCatalog {
        &mut self.catalog
    }

    /// Borrow the recursive workspace [`LayoutNode`] tree.
    #[must_use]
    pub const fn workspace_tree(&self) -> &LayoutNode {
        &self.workspace_tree
    }

    /// Active layout preset name.
    #[must_use]
    pub fn active_preset(&self) -> &str {
        &self.active_preset
    }

    /// Whether the Explorer app catalog sidebar is currently open.
    #[must_use]
    pub const fn is_explorer_open(&self) -> bool {
        self.explorer_sidebar_open
    }

    /// Show or hide the Explorer app catalog sidebar.
    pub const fn set_explorer_open(&mut self, open: bool) {
        self.explorer_sidebar_open = open;
    }

    /// Index of the selected app in the Explorer catalog.
    #[must_use]
    pub const fn explorer_selected(&self) -> usize {
        self.explorer_selected
    }

    /// Move the Explorer selection cursor forward (wrapping around).
    pub const fn select_catalog_next(&mut self) {
        if !self.catalog.is_empty() {
            self.explorer_selected = (self.explorer_selected + 1) % self.catalog.len();
        }
    }

    /// Move the Explorer selection cursor backward (wrapping around).
    pub const fn select_catalog_prev(&mut self) {
        if !self.catalog.is_empty() {
            self.explorer_selected =
                (self.explorer_selected + self.catalog.len() - 1) % self.catalog.len();
        }
    }

    /// Set the Explorer selection cursor by `app_id`, returning `true` if found.
    pub fn select_catalog_app(&mut self, app_id: &str) -> bool {
        self.catalog
            .entries()
            .iter()
            .position(|e| e.app_id == app_id)
            .is_some_and(|idx| {
                self.explorer_selected = idx;
                true
            })
    }

    /// Currently focused leaf `slot_id` inside `workspace_tree`.
    #[must_use]
    pub fn focused_slot_id(&self) -> Option<&str> {
        self.focused_slot_id.as_deref()
    }

    /// Current keyboard [`InputTarget`].
    #[must_use]
    pub const fn input_target(&self) -> &InputTarget {
        &self.input_target
    }

    /// Cumulative forced restart count (invariant: `0`).
    #[must_use]
    pub const fn restarts(&self) -> u64 {
        self.restarts
    }

    /// Total number of live child sessions (foreground + background).
    #[must_use]
    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    /// Number of currently open worlds in the underlying `WorldHub`.
    #[must_use]
    pub fn open_world_count(&self) -> usize {
        self.hub.open_count()
    }

    /// Look up a live child session by `session_id`.
    #[must_use]
    pub fn session(&self, session_id: &str) -> Option<&ChildPaneSession> {
        self.sessions.get(session_id)
    }

    /// Mutably look up a live child session by `session_id`.
    #[must_use]
    pub fn session_mut(&mut self, session_id: &str) -> Option<&mut ChildPaneSession> {
        self.sessions.get_mut(session_id)
    }

    /// Deterministic creation order of live session identifiers.
    #[must_use]
    pub fn session_order(&self) -> &[String] {
        &self.session_order
    }

    /// Currently focused live `session_id`, if any.
    #[must_use]
    pub fn focused_session_id(&self) -> Option<&str> {
        if let InputTarget::ChildPane(sid) = &self.input_target
            && self.sessions.contains_key(sid)
        {
            return Some(sid.as_str());
        }
        let leaf = find_leaf(&self.workspace_tree, self.focused_slot_id.as_deref()?)?;
        self.sessions
            .contains_key(&leaf.session_id)
            .then_some(leaf.session_id.as_str())
    }

    /// Borrow the currently focused [`ChildPaneSession`], if any.
    #[must_use]
    pub fn focused_session(&self) -> Option<&ChildPaneSession> {
        self.sessions.get(self.focused_session_id()?)
    }

    /// Produce [`DefaultLiveSession`] summaries for [`DefaultViewState::sync_live_sessions`].
    #[must_use]
    pub fn live_session_summaries(&self) -> Vec<DefaultLiveSession> {
        self.session_order
            .iter()
            .filter_map(|sid| self.sessions.get(sid).map(ChildPaneSession::to_summary))
            .collect()
    }

    /// Record the latest solved workspace rectangle for introspection descriptors.
    pub fn set_workspace_rect(&mut self, explore_graph: Rect) {
        let ws = self.workspace_rect_for_area(explore_graph);
        if ws.width > 0 && ws.height > 0 {
            self.last_workspace_rect = LayoutRect::new(
                u32::from(ws.x),
                u32::from(ws.y),
                u32::from(ws.width),
                u32::from(ws.height),
            );
        }
    }

    /// Compute the split-tree workspace rect inside `[1:Explore+Graph]`.
    #[must_use]
    pub fn workspace_rect_for_area(&self, explore_graph: Rect) -> Rect {
        if explore_graph.width < 2 || explore_graph.height < 2 {
            return Rect::default();
        }
        let inner = Rect::new(
            explore_graph.x.saturating_add(1),
            explore_graph.y.saturating_add(1),
            explore_graph.width.saturating_sub(2),
            explore_graph.height.saturating_sub(2),
        );
        explorer_regions(inner, self.explorer_sidebar_open).1
    }

    /// Solve the recursive workspace tree inside `workspace_rect`.
    #[must_use]
    pub fn solve_workspace(&self, workspace_rect: Rect) -> Vec<ResolvedSlot> {
        solve(
            &self.workspace_tree,
            LayoutRect::new(
                u32::from(workspace_rect.x),
                u32::from(workspace_rect.y),
                u32::from(workspace_rect.width),
                u32::from(workspace_rect.height),
            ),
        )
    }

    /// Launch `app_id` as a live isolated `WorldHub` child pane.
    ///
    /// Mounts into `target_slot` if supplied, otherwise the first unoccupied
    /// leaf in `workspace_tree`, otherwise automatically splits the focused leaf
    /// (refusing with [`LayoutError::MaxDepthExceeded`] BEFORE leasing a world).
    ///
    /// # Errors
    ///
    /// Returns an error if `app_id` is unknown or invalid, `target_slot` does
    /// not exist, splitting exceeds `MAX_DEPTH`, or `WorldHub` leasing fails.
    pub async fn launch_app(
        &mut self,
        app_id: &str,
        target_slot: Option<&str>,
        viewport: (u16, u16),
    ) -> anyhow::Result<String> {
        let entry = self
            .catalog
            .get(app_id)
            .cloned()
            .ok_or_else(|| anyhow!("unknown catalog app `{app_id}`"))?;
        let wasm_bytes = self.catalog.load_wasm(app_id)?;
        let placement = self.plan_launch_placement(target_slot, viewport)?;

        let num = self.next_session_num;
        let session_id = format!("sess-wasm-{num}");
        let world_name = allocate_world_name(&entry.app_id, num)?;
        let next_tick = self.clock_tick.saturating_add(1);

        let mut preview_tree = self.workspace_tree.clone();
        let (assigned_slot, did_split) = apply_launch_placement(
            &mut preview_tree,
            &placement,
            &entry.app_id,
            &session_id,
            &entry.name,
            EmbedMode::Embed,
        )?;
        activate_tab_containing(&mut preview_tree, &assigned_slot);
        let pane_vp = slot_viewport_in_tree(&preview_tree, &assigned_slot, viewport);

        let (lease, capability) = self
            .spawn_installed_world(&world_name, &entry.app_id, wasm_bytes)
            .await?;

        let is_pure = entry.is_pure && caps_are_pure(&entry.requested_caps);
        let mut session = ChildPaneSession {
            session_id: session_id.clone(),
            world_name: world_name.clone(),
            app_id: entry.app_id,
            title: entry.name,
            slot_id: Some(assigned_slot.clone()),
            page_id: DefaultViewPage::ExploreGraph.id().to_owned(),
            status: SessionStatus::Foreground,
            mode: EmbedMode::Embed,
            is_pure,
            requested_caps: entry.requested_caps,
            restart_count: 0,
            tick_count: 0,
            last_active_at: next_tick,
            last_sequence: 0,
            last_viewport: ChildPaneSession::clamp_viewport(pane_vp),
            last_raw_view: String::new(),
            last_surface: None,
            last_lines: Vec::new(),
            last_error: None,
            escalated: false,
            lease,
            capability,
        };
        if let Err(err) = session.refresh_view(pane_vp, next_tick).await {
            drop(session);
            let _ = self.hub.close(&world_name).await;
            self.opener.closed(&world_name);
            return Err(err);
        }

        if let LaunchPlacement::ExistingSlot(slot_id) = &placement {
            self.demote_slot_occupant(slot_id, None);
        }
        if did_split {
            self.next_slot_num = self.next_slot_num.saturating_add(1);
        }
        self.workspace_tree = preview_tree;
        self.next_session_num = self.next_session_num.saturating_add(1);
        self.clock_tick = next_tick;
        self.sessions.insert(session_id.clone(), session);
        self.session_order.push(session_id.clone());
        self.focused_slot_id = Some(assigned_slot);
        self.sync_input_target_with_focus();

        if did_split {
            self.refresh_visible_panes_except(viewport, Some(&session_id))
                .await;
        }
        Ok(session_id)
    }

    /// Launch the currently selected Explorer catalog app.
    ///
    /// # Errors
    ///
    /// Returns an error if the catalog is empty or [`Self::launch_app`] fails.
    pub async fn launch_selected_from_explorer(
        &mut self,
        viewport: (u16, u16),
    ) -> anyhow::Result<String> {
        let app_id = self
            .catalog
            .entries()
            .get(self.explorer_selected)
            .map(|e| e.app_id.clone())
            .ok_or_else(|| anyhow!("explorer catalog is empty"))?;
        self.launch_app(&app_id, None, viewport).await
    }

    /// Recursively split the focused leaf in `dir`, optionally launching `app_id`
    /// into the newly created leaf. Returns `session_id` when `app_id` is `Some`,
    /// or the new empty `slot_id` when `None`.
    ///
    /// # Errors
    ///
    /// Returns an error wrapping [`LayoutError::MaxDepthExceeded`] without mutating
    /// `workspace_tree` or leasing a world when `leaf_depth + 1 >= MAX_DEPTH`, or
    /// if no target slot exists or WASM loading fails.
    pub async fn split_slot(
        &mut self,
        dir: SplitDir,
        app_id: Option<&str>,
        viewport: (u16, u16),
    ) -> anyhow::Result<String> {
        let target_slot = self
            .focused_slot_id
            .clone()
            .or_else(|| first_slot_id(&self.workspace_tree))
            .ok_or_else(|| anyhow!("workspace tree has no leaf slot to split"))?;
        let depth = leaf_depth(&self.workspace_tree, &target_slot)
            .ok_or_else(|| anyhow!("focused slot `{target_slot}` not found"))?;
        if depth + 1 >= MAX_DEPTH {
            return Err(anyhow::Error::new(LayoutError::MaxDepthExceeded));
        }
        if let Some(id) = app_id {
            let _ = self.catalog.load_wasm(id)?;
        }

        let prev_tree = self.workspace_tree.clone();
        let prev_focus = self.focused_slot_id.clone();
        let prev_slot_num = self.next_slot_num;
        let new_slot_id = format!("slot-{}", self.next_slot_num);
        self.next_slot_num = self.next_slot_num.saturating_add(1);
        let empty_leaf = make_leaf(new_slot_id.clone(), "", "", "", EmbedMode::Embed);
        if let Err(err) =
            split_leaf_in_tree(&mut self.workspace_tree, &target_slot, dir, empty_leaf, 0)
        {
            self.workspace_tree = prev_tree;
            self.focused_slot_id = prev_focus;
            self.next_slot_num = prev_slot_num;
            return Err(anyhow::Error::new(err));
        }
        activate_tab_containing(&mut self.workspace_tree, &new_slot_id);
        self.focused_slot_id = Some(new_slot_id.clone());

        if let Some(id) = app_id {
            match self.launch_app(id, Some(&new_slot_id), viewport).await {
                Ok(sid) => {
                    self.refresh_visible_panes_except(viewport, Some(&sid))
                        .await;
                    Ok(sid)
                }
                Err(err) => {
                    self.workspace_tree = prev_tree;
                    self.focused_slot_id = prev_focus;
                    self.next_slot_num = prev_slot_num;
                    Err(err)
                }
            }
        } else {
            self.sync_input_target_with_focus();
            self.refresh_visible_panes_except(viewport, None).await;
            Ok(new_slot_id)
        }
    }

    /// Switch the workspace tree to a named layout preset while keeping EVERY
    /// live session running (`WorldLease` held, `restart_count == 0`).
    ///
    /// # Errors
    ///
    /// Returns an error if `preset_name` is unknown or refreshing panes fails.
    pub async fn switch_preset(
        &mut self,
        preset_name: &str,
        viewport: (u16, u16),
    ) -> anyhow::Result<()> {
        let mut next_tree = preset(preset_name)?;
        clear_all_leaf_bindings(&mut next_tree);
        let leaves: Vec<String> = collect_slots(&next_tree)
            .into_iter()
            .map(|l| l.slot_id)
            .collect();
        let prev_focused_sid = self.focused_session_id().map(str::to_owned);
        let ordered = self.prioritized_session_ids();
        let mut new_focused_slot = None;

        for (idx, sid) in ordered.into_iter().enumerate() {
            if let Some(slot_id) = leaves.get(idx) {
                if let Some(s) = self.sessions.get_mut(&sid) {
                    bind_leaf(
                        &mut next_tree,
                        slot_id,
                        &s.app_id,
                        &s.session_id,
                        &s.title,
                        s.mode,
                    );
                    s.slot_id = Some(slot_id.clone());
                    if s.status != SessionStatus::Faulted {
                        s.status = SessionStatus::Foreground;
                    }
                    if prev_focused_sid.as_deref() == Some(sid.as_str()) {
                        new_focused_slot = Some(slot_id.clone());
                    }
                }
            } else if let Some(s) = self.sessions.get_mut(&sid) {
                s.slot_id = None;
                if s.status != SessionStatus::Faulted {
                    s.status = SessionStatus::Background;
                }
                if self.input_target == InputTarget::ChildPane(sid) {
                    self.input_target = InputTarget::Shell;
                }
            }
        }

        let focus = new_focused_slot.or_else(|| leaves.first().cloned());
        if let Some(slot_id) = &focus {
            activate_tab_containing(&mut next_tree, slot_id);
        }
        self.workspace_tree = next_tree;
        self.active_preset = preset_name.to_owned();
        self.focused_slot_id = focus;
        self.sync_input_target_with_focus();
        self.refresh_visible_panes_except(viewport, None).await;
        Ok(())
    }

    /// Cycle to the next layout preset in [`PRESET_CYCLE`] with zero restarts.
    ///
    /// # Errors
    ///
    /// Returns an error if switching presets or refreshing panes fails.
    pub async fn cycle_preset(&mut self, viewport: (u16, u16)) -> anyhow::Result<&'static str> {
        let next_idx = PRESET_CYCLE
            .iter()
            .position(|&name| name == self.active_preset)
            .map_or(0, |idx| (idx + 1) % PRESET_CYCLE.len());
        let next = PRESET_CYCLE[next_idx];
        self.switch_preset(next, viewport).await?;
        Ok(next)
    }

    /// Background a live session into `[4:Apps/BG]` while keeping its `WorldLease`
    /// alive and `restart_count == 0`, resetting `input_target` if focused.
    ///
    /// # Errors
    ///
    /// Returns an error if `session_id` does not exist.
    pub fn background_session(&mut self, session_id: &str) -> anyhow::Result<()> {
        let old_slot = self
            .sessions
            .get(session_id)
            .ok_or_else(|| anyhow!("unknown session `{session_id}`"))?
            .slot_id
            .clone();
        if let Some(slot_id) = old_slot {
            clear_leaf_binding(&mut self.workspace_tree, &slot_id);
        }
        if let Some(s) = self.sessions.get_mut(session_id) {
            if s.status != SessionStatus::Faulted {
                s.status = SessionStatus::Background;
            }
            s.slot_id = None;
        }
        if self.input_target == InputTarget::ChildPane(session_id.to_owned()) {
            self.input_target = InputTarget::Shell;
        }
        Ok(())
    }

    /// Mount and focus a live session in `target_slot` (or a free/focused slot),
    /// cleanly demoting any prior occupant to `Background` (`restart_count == 0`).
    /// Idempotent when already foreground in the destination slot.
    ///
    /// # Errors
    ///
    /// Returns an error if `session_id` or `target_slot` does not exist, or if
    /// refreshing the pane view fails.
    pub async fn foreground_session(
        &mut self,
        session_id: &str,
        target_slot: Option<&str>,
        viewport: (u16, u16),
    ) -> anyhow::Result<()> {
        if !self.sessions.contains_key(session_id) {
            bail!("unknown session `{session_id}`");
        }
        let dest_slot = self.resolve_foreground_slot(session_id, target_slot)?;
        let already_mounted = self.sessions.get(session_id).is_some_and(|s| {
            s.status == SessionStatus::Foreground
                && s.slot_id.as_deref() == Some(dest_slot.as_str())
        });
        if !already_mounted {
            if let Some(old) = self
                .sessions
                .get(session_id)
                .and_then(|s| s.slot_id.clone())
            {
                clear_leaf_binding(&mut self.workspace_tree, &old);
            }
            self.demote_slot_occupant(&dest_slot, Some(session_id));
            if let Some(s) = self.sessions.get_mut(session_id) {
                bind_leaf(
                    &mut self.workspace_tree,
                    &dest_slot,
                    &s.app_id,
                    &s.session_id,
                    &s.title,
                    s.mode,
                );
                if s.status != SessionStatus::Faulted {
                    s.status = SessionStatus::Foreground;
                }
                s.slot_id = Some(dest_slot.clone());
            }
        }
        activate_tab_containing(&mut self.workspace_tree, &dest_slot);
        self.focused_slot_id = Some(dest_slot.clone());
        self.sync_input_target_with_focus();
        self.clock_tick = self.clock_tick.saturating_add(1);
        let tick = self.clock_tick;
        let pane_vp = self.slot_viewport(&dest_slot, viewport);
        if let Some(s) = self.sessions.get_mut(session_id)
            && let Err(err) = s.refresh_view(pane_vp, tick).await
        {
            s.last_error = Some(escape_free(&err.to_string()));
        }
        Ok(())
    }

    /// Explicitly close and shut down one child session, dropping its `WorldLease`
    /// and calling `WorldHub::close` so `open_world_count()` decrements immediately.
    ///
    /// # Errors
    ///
    /// Returns an error if `WorldHub::close` fails.
    pub async fn close_session(&mut self, session_id: &str) -> anyhow::Result<bool> {
        let Some(session) = self.sessions.remove(session_id) else {
            return Ok(false);
        };
        self.session_order.retain(|id| id != session_id);
        let world_name = session.world_name.clone();
        let closed_slot = session.slot_id.clone();
        if let Some(slot_id) = &closed_slot {
            clear_leaf_binding(&mut self.workspace_tree, slot_id);
        }
        if self.input_target == InputTarget::ChildPane(session_id.to_owned()) {
            self.input_target = InputTarget::Shell;
        }
        drop(session);
        let close_res = self.hub.close(&world_name).await;
        self.opener.closed(&world_name);
        let focus_lost = self.focused_slot_id.is_none()
            || (closed_slot.is_some() && closed_slot == self.focused_slot_id);
        if focus_lost {
            self.focused_slot_id = self
                .session_order
                .iter()
                .find_map(|sid| self.sessions.get(sid).and_then(|s| s.slot_id.clone()))
                .or_else(|| first_slot_id(&self.workspace_tree));
            if let Some(slot_id) = &self.focused_slot_id {
                activate_tab_containing(&mut self.workspace_tree, slot_id);
            }
            self.sync_input_target_with_focus();
        }
        let _ = close_res?;
        Ok(true)
    }

    /// Drop all child `WorldLease` handles, clear workspace slot bindings, reset
    /// input focus to shell, and shut down every open world in `WorldHub`.
    /// Safe and idempotent on repeat calls.
    pub async fn shutdown_all(&mut self) {
        self.sessions.clear();
        self.session_order.clear();
        self.input_target = InputTarget::Shell;
        clear_all_leaf_bindings(&mut self.workspace_tree);
        self.hub.shutdown_all().await;
        self.opener.clear_known();
    }

    /// Send bare UTF-8 bytes directly to `session_id` without appending `\n`/`\r`.
    ///
    /// Crash containment (design #21484): a world fault on input or
    /// on the post-input view refresh no longer propagates. The
    /// pane is moved to `Faulted`, the fault is recorded on its
    /// `last_error`, and this returns `Ok` — siblings and the host
    /// are untouched. Input addressed to an already-`Faulted` pane
    /// is dropped with `Ok` (routing falls back to the host until
    /// the pane is restarted).
    ///
    /// # Errors
    ///
    /// Returns an error only if `session_id` is unknown.
    pub async fn send_input_bytes(
        &mut self,
        session_id: &str,
        bytes: Vec<u8>,
        viewport: (u16, u16),
    ) -> anyhow::Result<()> {
        let pane_vp = self
            .sessions
            .get(session_id)
            .ok_or_else(|| anyhow!("unknown session `{session_id}`"))?
            .slot_id
            .as_deref()
            .map_or(viewport, |slot_id| self.slot_viewport(slot_id, viewport));
        self.clock_tick = self.clock_tick.saturating_add(1);
        let tick = self.clock_tick;
        let session = self
            .sessions
            .get_mut(session_id)
            .ok_or_else(|| anyhow!("unknown session `{session_id}`"))?;
        if session.status == SessionStatus::Faulted {
            return Ok(());
        }
        match session.send_input(bytes, pane_vp, tick).await {
            Ok(()) => Ok(()),
            Err(err) => {
                session.mark_faulted(&err.to_string());
                Ok(())
            }
        }
    }

    /// Restart a `Faulted` pane (design #21484): reopen its world
    /// by name through the hub — the same rebuild path a fresh
    /// launch takes — and remount the slot with its lease replaced.
    /// `restart_count` counts these fault restarts only; layout,
    /// page and breakpoint changes never increment it. A restart
    /// whose first refresh faults again returns the pane to
    /// `Faulted` and still returns `Ok` (the fault is contained).
    ///
    /// # Errors
    ///
    /// Returns an error if `session_id` is unknown, the pane is not
    /// `Faulted`, or the world cannot be reopened.
    pub async fn restart_faulted_pane(
        &mut self,
        session_id: &str,
        viewport: (u16, u16),
    ) -> anyhow::Result<()> {
        let (world_name, app_id, slot_id) = {
            let session = self
                .sessions
                .get(session_id)
                .ok_or_else(|| anyhow!("unknown session `{session_id}`"))?;
            if session.status != SessionStatus::Faulted {
                bail!("session `{session_id}` is not faulted");
            }
            (
                session.world_name.clone(),
                session.app_id.clone(),
                session.slot_id.clone(),
            )
        };
        let wasm_bytes = self.catalog.load_wasm(&app_id)?;
        let _ = self.hub.close(&world_name).await;
        self.opener.closed(&world_name);
        let (lease, capability) = self
            .spawn_installed_world(&world_name, &app_id, wasm_bytes)
            .await?;
        let pane_vp = slot_id
            .as_deref()
            .map_or(viewport, |slot_id| self.slot_viewport(slot_id, viewport));
        self.clock_tick = self.clock_tick.saturating_add(1);
        let tick = self.clock_tick;
        let session = self
            .sessions
            .get_mut(session_id)
            .ok_or_else(|| anyhow!("unknown session `{session_id}`"))?;
        session.lease = lease;
        session.capability = capability;
        session.restart_count = session.restart_count.saturating_add(1);
        session.last_sequence = 0;
        session.last_error = None;
        session.status = if session.slot_id.is_some() {
            SessionStatus::Foreground
        } else {
            SessionStatus::Background
        };
        if let Err(err) = session.refresh_view(pane_vp, tick).await {
            session.mark_faulted(&err.to_string());
        }
        Ok(())
    }

    /// Send bare UTF-8 text (without appending `\n` or `\r`) to `session_id`.
    ///
    /// # Errors
    ///
    /// Returns an error if `session_id` is unknown or input delivery fails.
    pub async fn send_input_str(
        &mut self,
        session_id: &str,
        text: &str,
        viewport: (u16, u16),
    ) -> anyhow::Result<()> {
        self.send_input_bytes(session_id, text.as_bytes().to_vec(), viewport)
            .await
    }

    /// Send bare UTF-8 input bytes to the currently focused child pane, if any.
    ///
    /// # Errors
    ///
    /// Returns an error if the focused world actor rejects input.
    pub async fn send_input_to_focused(
        &mut self,
        bytes: Vec<u8>,
        viewport: (u16, u16),
    ) -> anyhow::Result<bool> {
        let Some(sid) = self.focused_session_id().map(str::to_owned) else {
            return Ok(false);
        };
        self.send_input_bytes(&sid, bytes, viewport).await?;
        Ok(true)
    }

    /// Refresh `view_at` for every currently visible mounted child pane without
    /// mutating guest state or restarting any session.
    ///
    /// Per-pane guest refresh faults are isolated onto that pane's `last_error`
    /// field so healthy siblings still refresh cleanly.
    ///
    /// # Errors
    ///
    /// Reserved for host-level refresh errors; per-pane guest faults are
    /// recorded on [`ChildPaneSession::last_error`].
    pub async fn refresh_visible_panes(
        &mut self,
        workspace_viewport: (u16, u16),
    ) -> anyhow::Result<()> {
        self.refresh_visible_panes_except(workspace_viewport, None)
            .await;
        Ok(())
    }

    async fn refresh_visible_panes_except(
        &mut self,
        workspace_viewport: (u16, u16),
        skip_sid: Option<&str>,
    ) {
        let targets: Vec<(String, (u16, u16))> = self
            .solve_in_vp(workspace_viewport)
            .into_iter()
            .filter(|slot| {
                slot.active
                    && skip_sid != Some(slot.session_id.as_str())
                    && self.sessions.contains_key(&slot.session_id)
            })
            .map(|slot| (slot.session_id, rect_inner_vp(slot.rect)))
            .collect();
        for (sid, pane_vp) in targets {
            self.clock_tick = self.clock_tick.saturating_add(1);
            let tick = self.clock_tick;
            if let Some(session) = self.sessions.get_mut(&sid)
                && let Err(err) = session.refresh_view(pane_vp, tick).await
            {
                session.last_error = Some(escape_free(&err.to_string()));
            }
        }
    }

    /// Update foreground/background visibility of slot-mounted panes across MD/SM
    /// page switches while preserving `slot_id`, `WorldLease`, and `restart_count == 0`.
    pub fn sync_page_visibility(&mut self, explore_graph_visible: bool) {
        for session in self.sessions.values_mut() {
            // A faulted pane keeps its status across page switches
            // (design #21484): visibility sync must not resurrect it.
            if session.slot_id.is_some() && session.status != SessionStatus::Faulted {
                session.status = if explore_graph_visible {
                    SessionStatus::Foreground
                } else {
                    SessionStatus::Background
                };
            }
        }
        if !explore_graph_visible && matches!(self.input_target, InputTarget::ChildPane(_)) {
            self.input_target = InputTarget::Shell;
        }
    }

    /// Focus a workspace leaf by either `slot_id` or mounted `session_id`.
    ///
    /// # Errors
    ///
    /// Returns an error if `slot_or_session` matches neither a workspace slot
    /// nor a mounted live session.
    pub fn focus_slot(&mut self, slot_or_session: &str) -> anyhow::Result<()> {
        let target = if find_leaf(&self.workspace_tree, slot_or_session).is_some() {
            slot_or_session.to_owned()
        } else if let Some(session) = self.sessions.get(slot_or_session) {
            let Some(slot_id) = &session.slot_id else {
                bail!("session `{slot_or_session}` is backgrounded; foreground it first");
            };
            slot_id.clone()
        } else {
            bail!("unknown slot or session `{slot_or_session}`");
        };
        activate_tab_containing(&mut self.workspace_tree, &target);
        self.focused_slot_id = Some(target);
        self.sync_input_target_with_focus();
        Ok(())
    }

    /// Cycle `focused_slot_id` across leaves of `workspace_tree`.
    pub fn cycle_focus(&mut self, forward: bool) {
        let slots: Vec<String> = collect_slots(&self.workspace_tree)
            .into_iter()
            .map(|l| l.slot_id)
            .collect();
        if slots.is_empty() {
            self.focused_slot_id = None;
            self.sync_input_target_with_focus();
            return;
        }
        let cur = self
            .focused_slot_id
            .as_deref()
            .and_then(|id| slots.iter().position(|s| s == id))
            .unwrap_or(0);
        let next = if forward {
            (cur + 1) % slots.len()
        } else {
            (cur + slots.len() - 1) % slots.len()
        };
        let target = slots[next].clone();
        activate_tab_containing(&mut self.workspace_tree, &target);
        self.focused_slot_id = Some(target);
        self.sync_input_target_with_focus();
    }

    /// Switch keyboard routing into the currently focused child pane.
    pub fn enter_pane_input(&mut self) -> bool {
        self.focused_session_id()
            .map(str::to_owned)
            .is_some_and(|sid| {
                self.input_target = InputTarget::ChildPane(sid);
                true
            })
    }

    /// Escape keyboard routing back to shell navigation controls.
    pub fn exit_pane_input(&mut self) {
        self.input_target = InputTarget::Shell;
    }

    /// Check direct cross-pane IPC under `id_caps::composition_purity`.
    /// Fails closed with `ISOLATION_BOUNDARY_VIOLATION` on `Embed` panes.
    ///
    /// # Errors
    ///
    /// Returns [`CrossBoundaryRefusal`] when containment isolation forbids IPC.
    pub fn check_pane_ipc(
        &self,
        source_session_id: &str,
        target_session_id: &str,
        cap: &str,
    ) -> Result<(), CrossBoundaryRefusal> {
        let src = self.sessions.get(source_session_id);
        let dst = self.sessions.get(target_session_id);
        let src_app = src.map_or(source_session_id, |s| s.app_id.as_str());
        let dst_app = dst.map_or(target_session_id, |s| s.app_id.as_str());
        let mode = match (src.map(|s| s.mode), dst.map(|s| s.mode)) {
            (Some(EmbedMode::Integrate), Some(EmbedMode::Integrate)) => CompositionMode::Integrate,
            _ => CompositionMode::Embed,
        };
        check_cross_boundary_call(mode, src_app, dst_app, cap)
    }

    /// Evaluate composition purity of hosting `session_id` inside `parent_profile`
    /// via `id_caps::composition_purity::evaluate` and `PROVIDER_REGISTRY`.
    ///
    /// # Errors
    ///
    /// Returns an error if `session_id` does not exist.
    pub fn evaluate_pane_purity(
        &self,
        parent_profile: &CapabilityProfile,
        session_id: &str,
    ) -> anyhow::Result<CompositionOutcome> {
        let session = self
            .sessions
            .get(session_id)
            .ok_or_else(|| anyhow!("unknown session `{session_id}`"))?;
        Ok(evaluate(
            embed_to_composition(session.mode),
            parent_profile,
            &session.capability_profile(),
            &PROVIDER_REGISTRY,
        ))
    }

    /// Perform Tier 0–3 layout introspection for `requester_session_id`, gated
    /// and redacted by `id_core::layout::inspect_sessions`.
    ///
    /// # Errors
    ///
    /// Returns [`LayoutError::IntrospectionDenied`] when `granted_caps` does
    /// not authorize `requested_tier`.
    pub fn inspect_layout(
        &self,
        requester_session_id: &str,
        requested_tier: IntrospectionTier,
        granted_caps: &[&str],
    ) -> Result<IntrospectionView, LayoutError> {
        let slot_rects: BTreeMap<String, LayoutRect> =
            solve(&self.workspace_tree, self.last_workspace_rect)
                .into_iter()
                .map(|slot| (slot.slot_id, slot.rect))
                .collect();
        let descriptors: Vec<SessionDescriptor> = self
            .session_order
            .iter()
            .filter_map(|sid| self.sessions.get(sid))
            .map(|session| {
                let rect = session
                    .slot_id
                    .as_deref()
                    .and_then(|id| slot_rects.get(id).copied())
                    .unwrap_or_default();
                let focused = session.slot_id.is_some()
                    && session.slot_id.as_deref() == self.focused_slot_id.as_deref();
                session.to_descriptor(focused, rect)
            })
            .collect();
        inspect_sessions(
            requested_tier,
            granted_caps.iter().copied(),
            requester_session_id,
            &descriptors,
        )
    }

    fn plan_launch_placement(
        &self,
        target_slot: Option<&str>,
        viewport: (u16, u16),
    ) -> anyhow::Result<LaunchPlacement> {
        if let Some(slot_id) = target_slot {
            if find_leaf(&self.workspace_tree, slot_id).is_none() {
                bail!("unknown layout slot `{slot_id}`");
            }
            return Ok(LaunchPlacement::ExistingSlot(slot_id.to_owned()));
        }
        if let Some(free) = find_first_unoccupied_leaf(&self.workspace_tree, &self.sessions) {
            return Ok(LaunchPlacement::ExistingSlot(free));
        }
        let parent_slot = self
            .focused_slot_id
            .clone()
            .or_else(|| first_slot_id(&self.workspace_tree))
            .ok_or_else(|| anyhow!("workspace tree has no leaf slot"))?;
        let depth = leaf_depth(&self.workspace_tree, &parent_slot)
            .ok_or_else(|| anyhow!("focused slot `{parent_slot}` not found"))?;
        if depth + 1 >= MAX_DEPTH {
            return Err(anyhow::Error::new(LayoutError::MaxDepthExceeded));
        }
        let dir = if viewport.0 >= viewport.1.saturating_mul(2) {
            SplitDir::Horizontal
        } else {
            SplitDir::Vertical
        };
        Ok(LaunchPlacement::AutoSplit {
            parent_slot,
            dir,
            new_slot: format!("slot-{}", self.next_slot_num),
        })
    }

    async fn spawn_installed_world(
        &self,
        world_name: &str,
        app_id: &str,
        wasm_bytes: Vec<u8>,
    ) -> anyhow::Result<(WorldLease, JoinCapability)> {
        let lease = self
            .hub
            .lease(Some(world_name), Some(&self.admin_token))
            .await
            .map_err(|e| anyhow!("world lease failed for `{world_name}`: {}", e.message()))?;
        let claimed = module_hash(&wasm_bytes);
        if let Err(err) = lease
            .service()
            .install_wasm(
                Some(&self.admin_token),
                wasm_bytes,
                self.default_seed,
                &claimed,
            )
            .await
        {
            drop(lease);
            let _ = self.hub.close(world_name).await;
            self.opener.closed(world_name);
            bail!("install_wasm failed for `{app_id}`: {err:?}");
        }
        match lease
            .service()
            .world()
            .issue("tui", WorldScopes::GUEST)
            .await
        {
            Ok((_, cap)) => Ok((lease, cap)),
            Err(err) => {
                drop(lease);
                let _ = self.hub.close(world_name).await;
                self.opener.closed(world_name);
                Err(err)
            }
        }
    }

    fn sync_input_target_with_focus(&mut self) {
        if !matches!(self.input_target, InputTarget::ChildPane(_)) {
            return;
        }
        let next_sid = self
            .focused_slot_id
            .as_deref()
            .and_then(|slot_id| find_leaf(&self.workspace_tree, slot_id))
            .and_then(|leaf| self.sessions.get(&leaf.session_id))
            .filter(|s| s.status == SessionStatus::Foreground)
            .map(|s| s.session_id.clone());
        self.input_target = next_sid.map_or(InputTarget::Shell, InputTarget::ChildPane);
    }

    fn demote_slot_occupant(&mut self, slot_id: &str, exclude: Option<&str>) {
        let prev = find_leaf(&self.workspace_tree, slot_id)
            .map(|l| l.session_id.clone())
            .filter(|sid| exclude != Some(sid.as_str()) && self.sessions.contains_key(sid));
        if let Some(sid) = prev {
            if let Some(s) = self.sessions.get_mut(&sid) {
                if s.status != SessionStatus::Faulted {
                    s.status = SessionStatus::Background;
                }
                s.slot_id = None;
            }
            if self.input_target == InputTarget::ChildPane(sid) {
                self.input_target = InputTarget::Shell;
            }
        }
    }

    fn resolve_foreground_slot(
        &self,
        session_id: &str,
        target_slot: Option<&str>,
    ) -> anyhow::Result<String> {
        if let Some(slot) = target_slot {
            if find_leaf(&self.workspace_tree, slot).is_none() {
                bail!("unknown layout slot `{slot}`");
            }
            return Ok(slot.to_owned());
        }
        if let Some(existing) = self
            .sessions
            .get(session_id)
            .and_then(|s| s.slot_id.as_deref())
            && find_leaf(&self.workspace_tree, existing).is_some()
        {
            return Ok(existing.to_owned());
        }
        if let Some(free) = find_first_unoccupied_leaf(&self.workspace_tree, &self.sessions) {
            return Ok(free);
        }
        self.focused_slot_id
            .clone()
            .or_else(|| first_slot_id(&self.workspace_tree))
            .ok_or_else(|| anyhow!("workspace tree has no slot available"))
    }

    fn prioritized_session_ids(&self) -> Vec<String> {
        let (mut fg, mut bg) = (Vec::new(), Vec::new());
        for sid in &self.session_order {
            if let Some(s) = self.sessions.get(sid) {
                if s.status == SessionStatus::Foreground || s.slot_id.is_some() {
                    fg.push(sid.clone());
                } else {
                    bg.push(sid.clone());
                }
            }
        }
        fg.extend(bg);
        fg
    }

    fn solve_in_vp(&self, vp: (u16, u16)) -> Vec<ResolvedSlot> {
        solve(
            &self.workspace_tree,
            LayoutRect::new(0, 0, u32::from(vp.0), u32::from(vp.1)),
        )
    }

    fn slot_viewport(&self, slot_id: &str, vp: (u16, u16)) -> (u16, u16) {
        slot_viewport_in_tree(&self.workspace_tree, slot_id, vp)
    }

    fn next_background_session_id(&self) -> Option<String> {
        self.session_order.iter().find_map(|sid| {
            self.sessions
                .get(sid)
                .filter(|s| s.status == SessionStatus::Background && s.slot_id.is_none())
                .map(|_| sid.clone())
        })
    }
}

/// Interactive session pairing [`DefaultViewState`] with a live [`WorldPaneMux`].
#[derive(Debug)]
pub struct DefaultViewMuxSession {
    /// Outer 5-region responsive Default View state.
    pub state: DefaultViewState,
    /// Live concurrent `WorldHub` WASM pane multiplexer.
    pub mux: WorldPaneMux,
}

impl DefaultViewMuxSession {
    /// Construct a multiplexed Default View session from `state` and `mux`.
    #[must_use]
    pub fn new(state: DefaultViewState, mux: WorldPaneMux) -> Self {
        let mut session = Self { state, mux };
        session.sync_state();
        session
    }

    /// Construct a multiplexed Default View session discovering apps under `apps_root`.
    #[must_use]
    pub fn discover(apps_root: impl AsRef<Path>) -> Self {
        Self::new(DefaultViewState::new(), WorldPaneMux::discover(apps_root))
    }

    /// Compute the current `(width, height)` viewport of the split-tree workspace.
    #[must_use]
    pub fn workspace_viewport(&self) -> (u16, u16) {
        let areas = compute_areas(
            Rect::new(0, 0, self.state.cols, self.state.rows),
            &self.state,
        );
        let ws = self.mux.workspace_rect_for_area(areas.explore_graph);
        if ws.width > 0 && ws.height > 0 {
            (ws.width, ws.height)
        } else {
            (self.state.cols.max(1), self.state.rows.max(1))
        }
    }

    /// Synchronize outer [`DefaultViewState`] session summaries, workspace rect,
    /// and page-driven pane visibility.
    pub fn sync_state(&mut self) {
        let areas = compute_areas(
            Rect::new(0, 0, self.state.cols, self.state.rows),
            &self.state,
        );
        let visible = areas.explore_graph.width > 0 && areas.explore_graph.height > 0;
        self.mux.set_workspace_rect(areas.explore_graph);
        self.mux.sync_page_visibility(visible);
        self.state
            .sync_live_sessions(self.mux.live_session_summaries(), self.mux.restarts());
    }

    /// Handle one terminal [`Key`] asynchronously across shell navigation and
    /// focused child WASM pane input routing.
    ///
    /// # Errors
    ///
    /// Returns an error if a child pane WASM launch, split, preset switch, or
    /// input delivery fails.
    pub async fn handle_key_async(&mut self, key: &Key) -> anyhow::Result<DefaultViewAction> {
        if matches!(self.mux.input_target(), InputTarget::ChildPane(_)) {
            match key {
                Key::CtrlG => {
                    self.mux.exit_pane_input();
                    self.sync_state();
                }
                Key::Resize(cols, rows) => self.resize_and_refresh(*cols, *rows).await,
                _ => {
                    if let Some(bytes) = key_to_pane_bytes(key) {
                        let vp = self.workspace_viewport();
                        let _ = self.mux.send_input_to_focused(bytes, vp).await?;
                        self.sync_state();
                    }
                }
            }
            return Ok(DefaultViewAction::Redraw);
        }
        self.handle_shell_key(key).await
    }

    async fn handle_shell_key(&mut self, key: &Key) -> anyhow::Result<DefaultViewAction> {
        let vp = self.workspace_viewport();
        match key {
            Key::Esc | Key::CtrlC | Key::Char('q' | 'Q') => {
                self.mux.shutdown_all().await;
                self.sync_state();
                return Ok(DefaultViewAction::Quit);
            }
            Key::Resize(cols, rows) => self.resize_and_refresh(*cols, *rows).await,
            Key::Up | Key::Char('k' | 'K') => self.mux.select_catalog_prev(),
            Key::Down | Key::Char('j' | 'J') => self.mux.select_catalog_next(),
            Key::Enter | Key::Char('l' | 'L') => {
                if !self.mux.catalog().is_empty() {
                    let _ = self.mux.launch_selected_from_explorer(vp).await?;
                }
            }
            Key::Tab => self.step_page(true).await,
            Key::BackTab => self.step_page(false).await,
            Key::Char(ch) => self.handle_shell_char(*ch, vp).await?,
            _ => {}
        }
        self.sync_state();
        Ok(DefaultViewAction::Redraw)
    }

    async fn handle_shell_char(&mut self, ch: char, vp: (u16, u16)) -> anyhow::Result<()> {
        if let Some(page) = DefaultViewPage::from_key_char(ch) {
            self.select_page_and_sync(page).await;
            return Ok(());
        }
        match ch {
            'h' | 'H' => {
                let _ = self.mux.split_slot(SplitDir::Horizontal, None, vp).await?;
            }
            'v' | 'V' => {
                let _ = self.mux.split_slot(SplitDir::Vertical, None, vp).await?;
            }
            'p' | 'P' => {
                let _ = self.mux.cycle_preset(vp).await?;
            }
            '[' => {
                self.mux.cycle_focus(false);
                self.mux.refresh_visible_panes(vp).await?;
            }
            ']' => {
                self.mux.cycle_focus(true);
                self.mux.refresh_visible_panes(vp).await?;
            }
            'i' | 'I' => {
                let _ = self.mux.enter_pane_input();
            }
            'b' | 'B' => {
                if let Some(sid) = self.mux.focused_session_id().map(str::to_owned) {
                    self.mux.background_session(&sid)?;
                }
            }
            'f' | 'F' => {
                if let Some(sid) = self.mux.next_background_session_id() {
                    self.mux.foreground_session(&sid, None, vp).await?;
                }
            }
            'e' | 'E' => {
                self.mux.set_explorer_open(!self.mux.is_explorer_open());
                self.refresh_if_explore_visible().await;
            }
            'd' | 'D' => {
                self.state.drawer_open = !self.state.drawer_open;
                self.refresh_if_explore_visible().await;
            }
            _ => {}
        }
        Ok(())
    }

    /// Handle one line-oriented command asynchronously (`1..5`, `page`, `drawer`,
    /// `catalog`, `launch`, `preset`, `split`, `focus`, `send`, `bg`, `fg`,
    /// `close`, `tick`, `resize`, `quit`/`exit`).
    ///
    /// # Errors
    ///
    /// Returns an error if arguments are invalid or a multiplexer action fails.
    pub async fn handle_line_async(&mut self, raw_line: &str) -> anyhow::Result<DefaultViewAction> {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            return Ok(DefaultViewAction::Redraw);
        }
        if trimmed.eq_ignore_ascii_case("quit") || trimmed.eq_ignore_ascii_case("exit") {
            self.mux.shutdown_all().await;
            self.sync_state();
            return Ok(DefaultViewAction::Quit);
        }
        if let Some(page) = DefaultViewPage::from_token(trimmed) {
            self.select_page_and_sync(page).await;
            return Ok(DefaultViewAction::Redraw);
        }
        let (cmd, rest) = split_command_head(trimmed);
        self.dispatch_line_command(&cmd.to_ascii_lowercase(), rest)
            .await?;
        self.sync_state();
        Ok(DefaultViewAction::Redraw)
    }

    async fn dispatch_line_command(&mut self, cmd: &str, rest: &str) -> anyhow::Result<()> {
        let vp = self.workspace_viewport();
        match cmd {
            "page" => {
                if let Some(page) = DefaultViewPage::from_token(rest) {
                    self.select_page_and_sync(page).await;
                }
            }
            "drawer" => {
                self.state.drawer_open = !self.state.drawer_open;
                self.refresh_if_explore_visible().await;
            }
            "catalog" => {
                self.mux.set_explorer_open(true);
                self.refresh_if_explore_visible().await;
            }
            "launch" => {
                let app = rest.trim();
                let _ = if app.is_empty() {
                    self.mux.launch_selected_from_explorer(vp).await?
                } else {
                    self.mux.launch_app(app, None, vp).await?
                };
            }
            "preset" => self.mux.switch_preset(rest.trim(), vp).await?,
            "split" => self.handle_split_command(rest, vp).await?,
            "focus" => {
                self.mux.focus_slot(rest.trim())?;
                self.mux.refresh_visible_panes(vp).await?;
            }
            "send" => {
                let _ = self
                    .mux
                    .send_input_to_focused(rest.as_bytes().to_vec(), vp)
                    .await?;
            }
            "bg" => {
                let sid = self.resolve_session_arg(rest)?;
                self.mux.background_session(&sid)?;
            }
            "fg" => {
                let mut parts = rest.split_whitespace();
                let sid = parts
                    .next()
                    .ok_or_else(|| anyhow!("fg requires a session_id"))?;
                self.mux.foreground_session(sid, parts.next(), vp).await?;
            }
            "close" => {
                let sid = self.resolve_session_arg(rest)?;
                let _ = self.mux.close_session(&sid).await?;
            }
            "tick" => self.mux.refresh_visible_panes(vp).await?,
            "resize" => {
                let mut parts = rest.split_whitespace();
                if let Some(cols) = parts.next().and_then(|s| s.parse::<u16>().ok()) {
                    let rows = parts
                        .next()
                        .and_then(|s| s.parse::<u16>().ok())
                        .unwrap_or(self.state.rows);
                    self.resize_and_refresh(cols, rows).await;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn resolve_session_arg(&self, rest: &str) -> anyhow::Result<String> {
        let target = rest.trim();
        if !target.is_empty() {
            return Ok(target.to_owned());
        }
        self.mux
            .focused_session_id()
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("no focused session"))
    }

    async fn handle_split_command(&mut self, rest: &str, vp: (u16, u16)) -> anyhow::Result<()> {
        let mut parts = rest.split_whitespace();
        let dir_tok = parts
            .next()
            .ok_or_else(|| anyhow!("split requires direction `h` or `v`"))?;
        let dir = match dir_tok.to_ascii_lowercase().as_str() {
            "h" | "horz" | "horizontal" => SplitDir::Horizontal,
            "v" | "vert" | "vertical" => SplitDir::Vertical,
            other => bail!("unknown split direction `{other}`"),
        };
        let _ = self.mux.split_slot(dir, parts.next(), vp).await?;
        Ok(())
    }

    async fn step_page(&mut self, forward: bool) {
        let len = DefaultViewPage::ALL.len();
        let idx = self.state.active_page as usize;
        let next = if forward {
            (idx + 1) % len
        } else {
            (idx + len - 1) % len
        };
        self.select_page_and_sync(DefaultViewPage::ALL[next]).await;
    }

    async fn select_page_and_sync(&mut self, page: DefaultViewPage) {
        self.state.select_page(page);
        self.refresh_if_explore_visible().await;
    }

    async fn resize_and_refresh(&mut self, cols: u16, rows: u16) {
        self.state.resize(cols, rows);
        self.refresh_if_explore_visible().await;
    }

    async fn refresh_if_explore_visible(&mut self) {
        self.sync_state();
        let areas = compute_areas(
            Rect::new(0, 0, self.state.cols, self.state.rows),
            &self.state,
        );
        if areas.explore_graph.width > 0 && areas.explore_graph.height > 0 {
            let vp = self.workspace_viewport();
            self.mux.refresh_visible_panes_except(vp, None).await;
        }
        self.sync_state();
    }

    /// Render strictly escape-free (`0x1B`-free, zero C0/C1 control chars other
    /// than `\n`) text output with all 5 regions plus live mounted & backgrounded
    /// WASM pane lines.
    #[must_use]
    pub fn render_text_mode_with_mux(&self, cols: u16) -> String {
        let mut out = self.state.render_text_mode(cols);
        let _ = writeln!(
            out,
            "[PANES] preset={} open={} sessions={} restarts={}",
            escape_free(self.mux.active_preset()),
            self.mux.open_world_count(),
            self.mux.session_count(),
            self.mux.restarts()
        );
        for sid in self.mux.session_order() {
            let Some(s) = self.mux.session(sid) else {
                continue;
            };
            let slot = s.slot_id.as_deref().unwrap_or("background");
            let hdr = format!(
                "PANE session={} app={} slot={} status={} restarts={}",
                s.session_id,
                s.app_id,
                slot,
                status_tag(s.status),
                s.restart_count
            );
            let _ = writeln!(out, "{}", escape_free(&hdr));
            for line in s
                .last_lines
                .iter()
                .filter(|l| !l.trim().is_empty())
                .take(TEXT_MODE_MAX_LINES_PER_PANE)
            {
                let _ = writeln!(out, "  | {}", escape_free(line));
            }
        }
        out
    }
}

fn split_command_head(trimmed: &str) -> (&str, &str) {
    trimmed
        .find(char::is_whitespace)
        .map_or((trimmed, ""), |idx| {
            let after = &trimmed[idx..];
            (
                &trimmed[..idx],
                after
                    .strip_prefix(' ')
                    .unwrap_or_else(|| after.trim_start()),
            )
        })
}

fn key_to_pane_bytes(key: &Key) -> Option<Vec<u8>> {
    match key {
        Key::Up => Some(b"\x1b[A".to_vec()),
        Key::Down => Some(b"\x1b[B".to_vec()),
        Key::Left => Some(b"\x1b[D".to_vec()),
        Key::Right => Some(b"\x1b[C".to_vec()),
        Key::Enter => Some(b"\r".to_vec()),
        Key::Backspace => Some(b"\x7f".to_vec()),
        Key::Tab => Some(b"\t".to_vec()),
        Key::Esc => Some(b"\x1b".to_vec()),
        Key::Char(ch) => {
            let mut buf = [0_u8; 4];
            Some(ch.encode_utf8(&mut buf).as_bytes().to_vec())
        }
        Key::Paste(text) => Some(text.as_bytes().to_vec()),
        Key::BackTab | Key::CtrlC | Key::CtrlR | Key::CtrlG | Key::Resize(_, _) => None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const COUNTER_WASM: &[u8] =
        include_bytes!("../../../examples/roc-text-counter/text-counter.wasm");

    #[tokio::test]
    async fn narrow_open_explorer_keeps_a_visible_row_and_a_real_workspace() {
        let area = Rect::new(4, 5, 30, 10);
        let (catalogue, work) = explorer_regions(area, true);
        assert_eq!(catalogue, Some(Rect::new(4, 5, 30, 3)));
        assert_eq!(work, Rect::new(4, 8, 30, 7));
        assert_eq!(explorer_regions(area, false), (None, area));

        let mut mux = WorldPaneMux::new(AppCatalog::empty());
        mux.set_explorer_open(true);
        assert_eq!(mux.workspace_rect_for_area(Rect::new(3, 4, 32, 12)), work);
    }

    #[test]
    fn wide_and_tiny_explorer_geometry_preserve_existing_fallback() {
        let wide = Rect::new(4, 5, 36, 10);
        assert_eq!(
            explorer_regions(wide, true),
            (Some(Rect::new(4, 5, 24, 10)), Rect::new(28, 5, 12, 10),)
        );
        let short = Rect::new(4, 5, 35, 6);
        assert_eq!(explorer_regions(short, true), (None, short));
        let sliver = Rect::new(4, 5, 8, 8);
        assert_eq!(explorer_regions(sliver, true), (None, sliver));
        let first_legible = Rect::new(4, 5, 9, 7);
        assert_eq!(
            explorer_regions(first_legible, true),
            (Some(Rect::new(4, 5, 9, 3)), Rect::new(4, 8, 9, 4),)
        );
    }

    #[tokio::test]
    async fn wide_short_explorer_keeps_workspace_until_catalogue_has_a_row() {
        let mut mux = WorldPaneMux::new(AppCatalog::empty());
        mux.set_explorer_open(true);
        for height in [0, 1, 2] {
            let inner = Rect::new(4, 5, 36, height);
            assert_eq!(explorer_regions(inner, true), (None, inner));
            assert_eq!(
                mux.workspace_rect_for_area(Rect::new(3, 4, 38, height + 2)),
                inner
            );
        }
        assert!(mux.is_explorer_open());
        let inner = Rect::new(4, 5, 36, 3);
        let work = Rect::new(28, 5, 12, 3);
        assert_eq!(
            explorer_regions(inner, true),
            (Some(Rect::new(4, 5, 24, 3)), work)
        );
        assert_eq!(mux.workspace_rect_for_area(Rect::new(3, 4, 38, 5)), work);
    }

    #[tokio::test]
    async fn explorer_resize_draws_the_retained_selection_above_the_workspace() {
        use ratatui::{Terminal, backend::TestBackend};

        let mut catalog = AppCatalog::empty();
        for index in 0..20 {
            catalog.register_bytes(
                format!("app-{index:02}"),
                format!("App {index}"),
                COUNTER_WASM,
                true,
            );
        }
        let mut mux = WorldPaneMux::new(catalog);
        mux.set_explorer_open(true);
        assert!(mux.select_catalog_app("app-17"));
        let mut state = DefaultViewState::new();
        state.explorer_lines = vec!["Workspace intact".to_owned()];
        let draw = |cols, rows| {
            let mut terminal = Terminal::new(TestBackend::new(cols, rows)).unwrap();
            terminal
                .draw(|frame| {
                    let area = frame.area();
                    draw_explore_mux_region(frame, area, &state, &mux);
                })
                .unwrap();
            let buf = terminal.backend().buffer();
            (0..rows)
                .map(|row| {
                    (0..cols)
                        .map(|col| buf[(col, row)].symbol())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
        };

        let too_short = draw(32, 8);
        assert!(too_short.iter().any(|row| row.contains("Workspace intact")));
        assert!(!too_short.iter().any(|row| row.contains("app-17")));
        let narrow = draw(32, 9);
        assert!(narrow[2].contains("> [P] app-17"));
        assert!(!narrow.iter().any(|row| row.contains("app-16")));
        assert!(narrow[4].contains("Workspace intact"));
        let wide = draw(52, 10);
        assert!(wide.iter().any(|row| row.contains("> [P] app-17")));
        assert!(wide.iter().any(|row| row.contains("Workspace intact")));
        assert_eq!(mux.explorer_selected(), 17);
        mux.shutdown_all().await;
    }

    #[test]
    fn three_pane_focus_cycles_in_tab_order() {
        let order = [
            ThreePaneFocus::Tree,
            ThreePaneFocus::List,
            ThreePaneFocus::Detail,
            ThreePaneFocus::Tree,
        ];
        for pair in order.windows(2) {
            assert_eq!(pair[0].next(), pair[1]);
            assert_eq!(pair[1].prev(), pair[0]);
        }
    }

    #[test]
    fn three_pane_regions_split_wide_and_collapse_narrow() {
        let wide = Rect::new(0, 0, 90, 10);
        let [tree, list, detail] = three_pane_regions(wide, ThreePaneFocus::List);
        let (tree, list, detail) = (tree.unwrap(), list.unwrap(), detail.unwrap());
        assert_eq!(tree.width, EXPLORER_SIDEBAR_COLS);
        assert_eq!(tree.x + tree.width, list.x);
        assert_eq!(list.x + list.width, detail.x);
        assert_eq!(detail.x + detail.width, wide.width);
        let narrow = Rect::new(2, 3, THREE_PANE_MIN_WIDTH - 1, 10);
        assert_eq!(
            three_pane_regions(narrow, ThreePaneFocus::Detail),
            [None, None, Some(narrow)]
        );
        assert_eq!(
            three_pane_regions(Rect::new(0, 0, 90, 2), ThreePaneFocus::Tree),
            [Some(Rect::new(0, 0, 90, 2)), None, None]
        );
        assert_eq!(
            three_pane_regions(Rect::new(0, 0, 0, 0), ThreePaneFocus::Tree),
            [None, None, None]
        );
    }

    #[test]
    fn three_pane_draw_renders_all_panes_wide_and_focused_only_narrow() {
        use ratatui::{Terminal, backend::TestBackend};
        let lines: [Vec<String>; 3] = [
            vec!["world-a".to_owned()],
            vec!["item-1".to_owned()],
            vec!["detail-body".to_owned()],
        ];
        let render = |cols: u16, focus: ThreePaneFocus| {
            let mut terminal = Terminal::new(TestBackend::new(cols, 8)).unwrap();
            terminal
                .draw(|frame| {
                    let area = frame.area();
                    draw_three_pane(frame, area, focus, [&lines[0], &lines[1], &lines[2]]);
                })
                .unwrap();
            let buf = terminal.backend().buffer();
            (0..8)
                .map(|row| {
                    (0..cols)
                        .map(|col| buf[(col, row)].symbol())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        let wide = render(90, ThreePaneFocus::List);
        for needle in ["Tree", "List", "Detail", "world-a", "item-1", "detail-body"] {
            assert!(
                wide.contains(needle),
                "wide render missing {needle}:\n{wide}"
            );
        }
        let narrow = render(40, ThreePaneFocus::Detail);
        assert!(narrow.contains("Detail") && narrow.contains("detail-body"));
        assert!(!narrow.contains("world-a") && !narrow.contains("item-1"));
    }

    #[tokio::test]
    async fn opener_known_set_cleans_up_on_close_rollback_and_shutdown() {
        let mut catalog = AppCatalog::empty();
        catalog.register_bytes("counter", "Counter", COUNTER_WASM, true);
        catalog.register_bytes("bad", "Bad", b"not-a-wasm".as_slice(), true);
        let mut mux = WorldPaneMux::new(catalog);

        assert!(mux.launch_app("bad", None, (80, 24)).await.is_err());
        assert!(mux.opener.list().is_empty());

        let s1 = mux.launch_app("counter", None, (80, 24)).await.unwrap();
        let s2 = mux.launch_app("counter", None, (80, 24)).await.unwrap();
        assert_eq!(mux.opener.list().len(), 2);

        assert!(mux.close_session(&s1).await.unwrap());
        assert_eq!(mux.opener.list().len(), 1);
        assert!(mux.session(&s2).is_some());

        mux.shutdown_all().await;
        assert!(mux.opener.list().is_empty());
    }
}
