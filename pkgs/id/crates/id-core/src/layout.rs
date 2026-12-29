//! Pure recursive layout engine and Tier 0-3 introspection redaction filter.
//!
//! This module is the exact Rust mirror of `pkgs/id/packages/id-layout/Layout.roc`
//! (12 built-in presets plus the `id-default-home` alias, deterministic integer
//! solver with zero gaps/overlaps/overflows, hit-testing, slot collection,
//! checked tagged JSON encode/decode via [`crate::json_unique`], and XL/LG/MD/SM
//! multi-page breakpoint splitting) paired with the Tier 0-3 layout
//! introspection redaction filter matching `pkgs/id/examples/roc-web-wasm/web/embed.mjs`.
//!
//! ## Split Axis Convention
//!
//! - [`SplitDir::Horizontal`] (`"h"`): lays children left-to-right along the X
//!   axis (dividing `rect.width` into side-by-side columns).
//! - [`SplitDir::Vertical`] (`"v"`): lays children top-to-bottom along the Y
//!   axis (dividing `rect.height` into stacked rows).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json_unique::parse_json_without_duplicate_keys;

/// Maximum recursive nesting depth admitted by `solve`, `collect_slots`,
/// `encode`, and `decode` (mirrors `Layout.max_depth` in `Layout.roc`).
pub const MAX_DEPTH: usize = 64;

/// Tier 0 capability name (pure, messageless): own session/layout metadata only.
pub const CAP_LAYOUT_SELF: &str = "layout.self";
/// Tier 1 capability name (impure ambient read): slots on the requester's page.
pub const CAP_LAYOUT_INSPECT_PAGE: &str = "layout.inspect.page";
/// Tier 2 capability name (impure ambient read): foreground slots across all pages.
pub const CAP_LAYOUT_INSPECT_PAGES: &str = "layout.inspect.pages";
/// Tier 3 capability name (impure ambient read, sensor-like, excluded from `*`):
/// backgrounded, detached, and escalated session metadata across the workspace.
pub const CAP_LAYOUT_INSPECT_BACKGROUND: &str = "layout.inspect.background";

/// Canonical names of all 12 built-in layout presets (mirrors `Layout.preset_names`).
pub const PRESET_NAMES: &[&str] = &[
    "single",
    "split_v",
    "split_h",
    "quarters",
    "thirds_v",
    "thirds_h",
    "1m3",
    "2m3",
    "side_panel",
    "multi_side_panel",
    "tabbed",
    "id_default_home",
];

/// Errors returned by layout decoding, preset lookup, and gated introspection.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LayoutError {
    /// Input JSON was malformed, carried duplicate object keys, failed field
    /// type/range validation, or named an unknown `kind`.
    #[error("invalid layout JSON: {0}")]
    InvalidJson(String),
    /// Preset name did not match any built-in preset or supported alias.
    #[error("unknown layout preset: {0}")]
    UnknownPreset(String),
    /// Recursive layout tree exceeded [`MAX_DEPTH`].
    #[error("layout nesting depth exceeds maximum ({MAX_DEPTH})")]
    MaxDepthExceeded,
    /// Caller lacked the required capability for the requested introspection tier.
    #[error("layout introspection tier {tier:?} denied (requires capability `{required_cap}`)")]
    IntrospectionDenied {
        /// Requested introspection tier.
        tier: IntrospectionTier,
        /// Minimum capability name required to access `tier`.
        required_cap: &'static str,
    },
}

/// Integer layout rectangle in character cells or pixels.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rect {
    /// Left origin coordinate.
    pub x: u32,
    /// Top origin coordinate.
    pub y: u32,
    /// Width along the X axis.
    pub width: u32,
    /// Height along the Y axis.
    pub height: u32,
}

impl Rect {
    /// Construct a rectangle at `(x, y)` with `(width, height)`.
    #[must_use]
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// Composition mode for a leaf slot (`"embed"` vs `"integrate"`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbedMode {
    /// Isolated containment: outer layout holds an opaque handle only.
    #[default]
    Embed,
    /// Integrated composition: parent and child merge permissions.
    Integrate,
}

impl EmbedMode {
    /// Wire string representation (`"embed"` or `"integrate"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Embed => "embed",
            Self::Integrate => "integrate",
        }
    }

    /// Parse a wire string strictly.
    pub fn parse_strict(value: &str) -> Result<Self, LayoutError> {
        match value {
            "embed" => Ok(Self::Embed),
            "integrate" => Ok(Self::Integrate),
            other => Err(LayoutError::InvalidJson(format!(
                "invalid embed mode {other:?}"
            ))),
        }
    }
}

/// Axis along which a [`LayoutNode::Split`] distributes its children.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SplitDir {
    /// Stacked top-to-bottom along the Y axis (wire tag `"v"`).
    #[serde(rename = "v", alias = "vertical")]
    Vertical,
    /// Side-by-side left-to-right along the X axis (wire tag `"h"`).
    #[serde(rename = "h", alias = "horizontal")]
    Horizontal,
}

impl SplitDir {
    /// Canonical wire string representation (`"v"` or `"h"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Vertical => "v",
            Self::Horizontal => "h",
        }
    }

    /// Parse `"v"`/`"vertical"` or `"h"`/`"horizontal"`.
    pub fn parse_strict(value: &str) -> Result<Self, LayoutError> {
        match value {
            "v" | "vertical" => Ok(Self::Vertical),
            "h" | "horizontal" => Ok(Self::Horizontal),
            other => Err(LayoutError::InvalidJson(format!(
                "invalid split dir {other:?}"
            ))),
        }
    }
}

/// Edge position of a side panel inside [`LayoutNode::SidePanel`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SidePos {
    /// Left column panel inside the middle band.
    Left,
    /// Right column panel inside the middle band.
    Right,
    /// Full-width top banner above the middle band.
    Top,
    /// Full-width bottom bar below the middle band.
    Bottom,
}

impl SidePos {
    /// Wire string representation (`"left"`, `"right"`, `"top"`, or `"bottom"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }

    /// Parse a wire string strictly.
    pub fn parse_strict(value: &str) -> Result<Self, LayoutError> {
        match value {
            "left" => Ok(Self::Left),
            "right" => Ok(Self::Right),
            "top" => Ok(Self::Top),
            "bottom" => Ok(Self::Bottom),
            other => Err(LayoutError::InvalidJson(format!(
                "invalid side pos {other:?}"
            ))),
        }
    }
}

/// Edge placement of the tab strip inside [`LayoutNode::Tabs`].
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabBarPos {
    /// Tab strip sits at the top edge (`"top"`).
    #[default]
    Top,
    /// Tab strip sits at the bottom edge (`"bottom"`).
    Bottom,
}

impl TabBarPos {
    /// Wire string representation (`"top"` or `"bottom"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }

    /// Parse a wire string strictly.
    pub fn parse_strict(value: &str) -> Result<Self, LayoutError> {
        match value {
            "top" => Ok(Self::Top),
            "bottom" => Ok(Self::Bottom),
            other => Err(LayoutError::InvalidJson(format!(
                "invalid tab bar_pos {other:?}"
            ))),
        }
    }
}

/// Responsive viewport breakpoint (pixels or terminal columns).
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Breakpoint {
    /// Extra-large (`>= 1280px` or `>= 120 cols`): full composite layout.
    XL,
    /// Large (`>= 1024px` or `>= 90 cols`): right collapsible panels split to drawers.
    LG,
    /// Medium (`>= 640px` or `>= 60 cols`): adaptive multi-page split.
    MD,
    /// Small (`< 640px` or `< 60 cols`): 1 pane per switchable page.
    SM,
}

impl Breakpoint {
    /// Classify pixel width into `XL`/`LG`/`MD`/`SM` (`1280/1024/640`).
    #[must_use]
    pub const fn from_px(width_px: u32) -> Self {
        if width_px >= 1280 {
            Self::XL
        } else if width_px >= 1024 {
            Self::LG
        } else if width_px >= 640 {
            Self::MD
        } else {
            Self::SM
        }
    }

    /// Classify terminal column width into `XL`/`LG`/`MD`/`SM` (`120/90/60`).
    #[must_use]
    pub const fn from_cols(cols: u32) -> Self {
        if cols >= 120 {
            Self::XL
        } else if cols >= 90 {
            Self::LG
        } else if cols >= 60 {
            Self::MD
        } else {
            Self::SM
        }
    }

    /// Wire string representation (`"xl"`, `"lg"`, `"md"`, or `"sm"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::XL => "xl",
            Self::LG => "lg",
            Self::MD => "md",
            Self::SM => "sm",
        }
    }
}

/// Opaque metadata carried by a leaf slot in a [`LayoutNode`] tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeafData {
    /// Stable slot identifier within the layout tree.
    pub slot_id: String,
    /// Hosted app identifier (empty when unassigned).
    #[serde(default)]
    pub app_id: String,
    /// Opaque `SessionPool` session identifier.
    #[serde(default)]
    pub session_id: String,
    /// Display title for headers and responsive page tabs.
    #[serde(default)]
    pub title: String,
    /// Advisory minimum width.
    #[serde(default)]
    pub min_w: u32,
    /// Advisory minimum height.
    #[serde(default)]
    pub min_h: u32,
    /// Containment vs integration composition mode.
    #[serde(default)]
    pub mode: EmbedMode,
}

/// One docked panel inside [`LayoutNode::SidePanel`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SideSpec {
    /// Edge position (`left`, `right`, `top`, `bottom`).
    pub pos: SidePos,
    /// Relative percentage weight (defaults to `20` on decode if omitted).
    #[serde(default = "default_side_weight")]
    pub weight: u16,
    /// Whether responsive breakpoints may collapse this panel to a drawer/page.
    #[serde(default)]
    pub collapsible: bool,
    /// Nested layout subtree docked in this panel.
    pub node: LayoutNode,
}

const fn default_side_weight() -> u16 {
    20
}

/// One tab entry inside [`LayoutNode::Tabs`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabSpec {
    /// Stable tab identifier.
    pub id: String,
    /// Display label (defaults to `id` on decode if omitted).
    pub label: String,
    /// Optional short badge string (e.g., background session count).
    #[serde(default)]
    pub badge: String,
    /// Nested layout subtree rendered when this tab is active.
    pub node: LayoutNode,
}

/// Recursive pure layout tree mirroring `LayoutNode` in `Layout.roc`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LayoutNode {
    /// Single leaf slot holding an opaque app/session handle.
    Leaf(LeafData),
    /// Weighted linear split along a vertical or horizontal axis.
    Split {
        /// Split direction (`"v"` top-to-bottom, `"h"` left-to-right).
        dir: SplitDir,
        /// Per-child relative weights.
        weights: Vec<u16>,
        /// Child subtrees.
        children: Vec<Self>,
    },
    /// Weighted 2D grid laid out in row-major order.
    Grid {
        /// Relative column weights.
        cols: Vec<u16>,
        /// Relative row weights.
        rows: Vec<u16>,
        /// Row-major cell subtrees.
        cells: Vec<Self>,
    },
    /// Center workspace surrounded by optional docked side panels.
    SidePanel {
        /// Docked side panels around `center`.
        sides: Vec<SideSpec>,
        /// Primary center subtree.
        center: Box<Self>,
    },
    /// Tabbed container keeping inactive tabs alive in `collect_slots`.
    Tabs {
        /// Tab strip edge (`"top"` or `"bottom"`).
        #[serde(default)]
        bar_pos: TabBarPos,
        /// Active tab index (reduced modulo `tabs.len()`).
        #[serde(default)]
        active_idx: u32,
        /// Ordered list of tabs.
        tabs: Vec<TabSpec>,
    },
}

impl LayoutNode {
    /// Convenience leaf constructor matching `Layout.leaf` in `Layout.roc`.
    #[must_use]
    pub fn leaf(slot_id: &str, app_id: &str, session_id: &str, title: &str) -> Self {
        Self::Leaf(LeafData {
            slot_id: slot_id.to_owned(),
            app_id: app_id.to_owned(),
            session_id: session_id.to_owned(),
            title: title.to_owned(),
            min_w: 0,
            min_h: 0,
            mode: EmbedMode::Embed,
        })
    }
}

/// Concrete solved slot rectangle emitted by [`solve`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedSlot {
    /// Slot identifier.
    pub slot_id: String,
    /// Hosted app identifier.
    pub app_id: String,
    /// Opaque `SessionPool` session identifier.
    pub session_id: String,
    /// Slot title.
    pub title: String,
    /// Composition mode.
    pub mode: EmbedMode,
    /// Resolved integer rectangle (`0x0` for inactive tab descendants).
    pub rect: Rect,
    /// Whether this slot is currently visible/active for hit-testing.
    pub active: bool,
}

/// One switchable page emitted by [`split_for_breakpoint`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageView {
    /// Stable page identifier.
    pub id: String,
    /// Human-readable page tab label.
    pub label: String,
    /// Root layout tree rendered on this page.
    pub root: LayoutNode,
}

// =============================================================================
// All 12 Built-In Presets (plus `id-default-home` alias)
// =============================================================================

/// Resolve any of the 12 built-in presets by name (also accepts `"id-default-home"`).
pub fn preset(name: &str) -> Result<LayoutNode, LayoutError> {
    match name {
        "single" => Ok(preset_single()),
        "split_v" => Ok(preset_split_v()),
        "split_h" => Ok(preset_split_h()),
        "quarters" => Ok(preset_quarters()),
        "thirds_v" => Ok(preset_thirds_v()),
        "thirds_h" => Ok(preset_thirds_h()),
        "1m3" => Ok(preset_1m3()),
        "2m3" => Ok(preset_2m3()),
        "side_panel" => Ok(preset_side_panel()),
        "multi_side_panel" => Ok(preset_multi_side_panel()),
        "tabbed" => Ok(preset_tabbed()),
        "id_default_home" | "id-default-home" => Ok(preset_id_default_home()),
        other => Err(LayoutError::UnknownPreset(other.to_owned())),
    }
}

/// Built-in `single` preset.
#[must_use]
pub fn preset_single() -> LayoutNode {
    LayoutNode::leaf("main", "", "sess_main", "Main")
}

/// Built-in `split_v` preset (top / bottom).
#[must_use]
pub fn preset_split_v() -> LayoutNode {
    LayoutNode::Split {
        dir: SplitDir::Vertical,
        weights: vec![50, 50],
        children: vec![
            LayoutNode::leaf("top", "", "sess_top", "Top"),
            LayoutNode::leaf("bottom", "", "sess_bottom", "Bottom"),
        ],
    }
}

/// Built-in `split_h` preset (left / right).
#[must_use]
pub fn preset_split_h() -> LayoutNode {
    LayoutNode::Split {
        dir: SplitDir::Horizontal,
        weights: vec![50, 50],
        children: vec![
            LayoutNode::leaf("left", "", "sess_left", "Left"),
            LayoutNode::leaf("right", "", "sess_right", "Right"),
        ],
    }
}

/// Built-in `quarters` 2x2 grid preset.
#[must_use]
pub fn preset_quarters() -> LayoutNode {
    LayoutNode::Grid {
        cols: vec![50, 50],
        rows: vec![50, 50],
        cells: vec![
            LayoutNode::leaf("top_left", "", "sess_tl", "Top Left"),
            LayoutNode::leaf("top_right", "", "sess_tr", "Top Right"),
            LayoutNode::leaf("bottom_left", "", "sess_bl", "Bottom Left"),
            LayoutNode::leaf("bottom_right", "", "sess_br", "Bottom Right"),
        ],
    }
}

/// Built-in `thirds_v` vertical 3-row split preset.
#[must_use]
pub fn preset_thirds_v() -> LayoutNode {
    LayoutNode::Split {
        dir: SplitDir::Vertical,
        weights: vec![1, 1, 1],
        children: vec![
            LayoutNode::leaf("top", "", "sess_top", "Top"),
            LayoutNode::leaf("middle", "", "sess_middle", "Middle"),
            LayoutNode::leaf("bottom", "", "sess_bottom", "Bottom"),
        ],
    }
}

/// Built-in `thirds_h` horizontal 3-column split preset.
#[must_use]
pub fn preset_thirds_h() -> LayoutNode {
    LayoutNode::Split {
        dir: SplitDir::Horizontal,
        weights: vec![1, 1, 1],
        children: vec![
            LayoutNode::leaf("left", "", "sess_left", "Left"),
            LayoutNode::leaf("center", "", "sess_center", "Center"),
            LayoutNode::leaf("right", "", "sess_right", "Right"),
        ],
    }
}

/// Built-in `1m3` preset (1 main pane + 3 stacked secondary panes).
#[must_use]
pub fn preset_1m3() -> LayoutNode {
    LayoutNode::Split {
        dir: SplitDir::Horizontal,
        weights: vec![60, 40],
        children: vec![
            LayoutNode::leaf("main", "", "sess_main", "Main"),
            LayoutNode::Split {
                dir: SplitDir::Vertical,
                weights: vec![1, 1, 1],
                children: vec![
                    LayoutNode::leaf("sub_1", "", "sess_sub_1", "Secondary 1"),
                    LayoutNode::leaf("sub_2", "", "sess_sub_2", "Secondary 2"),
                    LayoutNode::leaf("sub_3", "", "sess_sub_3", "Secondary 3"),
                ],
            },
        ],
    }
}

/// Built-in `2m3` preset (2 stacked main panes + 3 stacked secondary panes).
#[must_use]
pub fn preset_2m3() -> LayoutNode {
    LayoutNode::Split {
        dir: SplitDir::Horizontal,
        weights: vec![60, 40],
        children: vec![
            LayoutNode::Split {
                dir: SplitDir::Vertical,
                weights: vec![50, 50],
                children: vec![
                    LayoutNode::leaf("main_1", "", "sess_main_1", "Main 1"),
                    LayoutNode::leaf("main_2", "", "sess_main_2", "Main 2"),
                ],
            },
            LayoutNode::Split {
                dir: SplitDir::Vertical,
                weights: vec![1, 1, 1],
                children: vec![
                    LayoutNode::leaf("sub_1", "", "sess_sub_1", "Secondary 1"),
                    LayoutNode::leaf("sub_2", "", "sess_sub_2", "Secondary 2"),
                    LayoutNode::leaf("sub_3", "", "sess_sub_3", "Secondary 3"),
                ],
            },
        ],
    }
}

/// Built-in `side_panel` preset (collapsible left sidebar + main center).
#[must_use]
pub fn preset_side_panel() -> LayoutNode {
    LayoutNode::SidePanel {
        sides: vec![SideSpec {
            pos: SidePos::Left,
            weight: 25,
            collapsible: true,
            node: LayoutNode::leaf("sidebar", "", "sess_sidebar", "Sidebar"),
        }],
        center: Box::new(LayoutNode::leaf("main", "", "sess_main", "Main")),
    }
}

/// Built-in `multi_side_panel` preset (collapsible left & right panels + center).
#[must_use]
pub fn preset_multi_side_panel() -> LayoutNode {
    LayoutNode::SidePanel {
        sides: vec![
            SideSpec {
                pos: SidePos::Left,
                weight: 20,
                collapsible: true,
                node: LayoutNode::leaf("left_panel", "", "sess_left_panel", "Left Panel"),
            },
            SideSpec {
                pos: SidePos::Right,
                weight: 20,
                collapsible: true,
                node: LayoutNode::leaf("right_panel", "", "sess_right_panel", "Right Panel"),
            },
        ],
        center: Box::new(LayoutNode::leaf("main", "", "sess_main", "Main")),
    }
}

/// Built-in `tabbed` 3-tab preset.
#[must_use]
pub fn preset_tabbed() -> LayoutNode {
    LayoutNode::Tabs {
        bar_pos: TabBarPos::Top,
        active_idx: 0,
        tabs: vec![
            TabSpec {
                id: "tab_1".to_owned(),
                label: "Tab 1".to_owned(),
                badge: String::new(),
                node: LayoutNode::leaf("tab_1", "", "sess_tab_1", "Tab 1"),
            },
            TabSpec {
                id: "tab_2".to_owned(),
                label: "Tab 2".to_owned(),
                badge: String::new(),
                node: LayoutNode::leaf("tab_2", "", "sess_tab_2", "Tab 2"),
            },
            TabSpec {
                id: "tab_3".to_owned(),
                label: "Tab 3".to_owned(),
                badge: String::new(),
                node: LayoutNode::leaf("tab_3", "", "sess_tab_3", "Tab 3"),
            },
        ],
    }
}

/// Built-in `id_default_home` (`id-default-home`) composite home layout.
#[must_use]
pub fn preset_id_default_home() -> LayoutNode {
    LayoutNode::SidePanel {
        sides: vec![
            SideSpec {
                pos: SidePos::Top,
                weight: 8,
                collapsible: true,
                node: LayoutNode::leaf("qotd", "qotd", "sess_qotd", "QOTD"),
            },
            SideSpec {
                pos: SidePos::Left,
                weight: 24,
                collapsible: true,
                node: LayoutNode::leaf("stream", "stream", "sess_stream", "Stream"),
            },
            SideSpec {
                pos: SidePos::Right,
                weight: 24,
                collapsible: true,
                node: LayoutNode::leaf("discover", "discover", "sess_discover", "Discover"),
            },
            SideSpec {
                pos: SidePos::Bottom,
                weight: 10,
                collapsible: false,
                node: LayoutNode::Tabs {
                    bar_pos: TabBarPos::Bottom,
                    active_idx: 0,
                    tabs: vec![TabSpec {
                        id: "apps".to_owned(),
                        label: "Apps/BG".to_owned(),
                        badge: "0".to_owned(),
                        node: LayoutNode::leaf("apps", "apps-bar", "sess_apps", "Apps/BG"),
                    }],
                },
            },
        ],
        center: Box::new(LayoutNode::leaf(
            "explore_graph",
            "graph-explorer",
            "sess_explore_graph",
            "Explore+Graph",
        )),
    }
}

// =============================================================================
// Deterministic Integer Layout Solver
// =============================================================================

/// Partition `total` integer units across `count` buckets proportionally to
/// `weights`, guaranteeing `sum(result) == total` with zero gaps and safe
/// all-zero fallback.
#[must_use]
pub fn partition_span(total: u32, weights: &[u16], count: usize) -> Vec<u32> {
    if count == 0 {
        return Vec::new();
    }
    if total == 0 {
        return vec![0; count];
    }
    let raw_weights: Vec<u64> = (0..count)
        .map(|i| weights.get(i).copied().map_or(1, u64::from))
        .collect();
    let raw_sum: u64 = raw_weights.iter().copied().sum();
    let (eff_weights, eff_sum): (Vec<u64>, u64) = if raw_sum == 0 {
        let count_u64 = u64::try_from(count).unwrap_or(u64::MAX);
        (vec![1; count], count_u64)
    } else {
        (raw_weights, raw_sum)
    };
    let total_u64 = u64::from(total);
    let mut bases: Vec<u32> = eff_weights
        .iter()
        .map(|&w| {
            let share = total_u64.saturating_mul(w) / eff_sum;
            u32::try_from(share).unwrap_or(u32::MAX)
        })
        .collect();
    let used: u64 = bases.iter().map(|&b| u64::from(b)).sum();
    let mut rem = total_u64.saturating_sub(used);
    for (base, &w) in bases.iter_mut().zip(eff_weights.iter()) {
        if rem > 0 && w > 0 {
            *base = base.saturating_add(1);
            rem -= 1;
        }
    }
    bases
}

fn prefix_offsets(spans: &[u32], origin: u32) -> Vec<u32> {
    let mut cur = origin;
    let mut out = Vec::with_capacity(spans.len());
    for &s in spans {
        out.push(cur);
        cur = cur.saturating_add(s);
    }
    out
}

/// Solve a recursive [`LayoutNode`] into concrete integer rectangles inside `rect`.
#[must_use]
pub fn solve(node: &LayoutNode, rect: Rect) -> Vec<ResolvedSlot> {
    let mut out = Vec::new();
    solve_inner(node, rect, true, 0, &mut out);
    out
}

fn solve_inner(
    node: &LayoutNode,
    rect: Rect,
    active: bool,
    depth: usize,
    out: &mut Vec<ResolvedSlot>,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    match node {
        LayoutNode::Leaf(data) => {
            out.push(ResolvedSlot {
                slot_id: data.slot_id.clone(),
                app_id: data.app_id.clone(),
                session_id: data.session_id.clone(),
                title: data.title.clone(),
                mode: data.mode,
                rect,
                active,
            });
        }
        LayoutNode::Split {
            dir,
            weights,
            children,
        } => {
            let count = children.len();
            if count == 0 {
                return;
            }
            let total_span = match dir {
                SplitDir::Horizontal => rect.width,
                SplitDir::Vertical => rect.height,
            };
            let spans = partition_span(total_span, weights, count);
            let mut offset = 0u32;
            for (child, &span) in children.iter().zip(spans.iter()) {
                let child_rect = match dir {
                    SplitDir::Horizontal => {
                        Rect::new(rect.x.saturating_add(offset), rect.y, span, rect.height)
                    }
                    SplitDir::Vertical => {
                        Rect::new(rect.x, rect.y.saturating_add(offset), rect.width, span)
                    }
                };
                solve_inner(child, child_rect, active, depth + 1, out);
                offset = offset.saturating_add(span);
            }
        }
        LayoutNode::Grid { cols, rows, cells } => {
            let num_cols = cols.len();
            let num_rows = rows.len();
            if num_cols == 0 || num_rows == 0 || cells.is_empty() {
                return;
            }
            let col_spans = partition_span(rect.width, cols, num_cols);
            let row_spans = partition_span(rect.height, rows, num_rows);
            let col_xs = prefix_offsets(&col_spans, rect.x);
            let row_ys = prefix_offsets(&row_spans, rect.y);
            for (idx, cell) in cells.iter().enumerate() {
                let r = idx / num_cols;
                let c = idx % num_cols;
                if r >= num_rows {
                    continue;
                }
                let cell_rect = Rect::new(
                    col_xs.get(c).copied().unwrap_or(rect.x),
                    row_ys.get(r).copied().unwrap_or(rect.y),
                    col_spans.get(c).copied().unwrap_or(0),
                    row_spans.get(r).copied().unwrap_or(0),
                );
                solve_inner(cell, cell_rect, active, depth + 1, out);
            }
        }
        LayoutNode::SidePanel { sides, center } => {
            solve_side_panel(sides, center, rect, active, depth, out);
        }
        LayoutNode::Tabs {
            bar_pos,
            active_idx,
            tabs,
        } => {
            let count = tabs.len();
            if count == 0 {
                return;
            }
            let count_u64 = u64::try_from(count).unwrap_or(1);
            let active_i = usize::try_from(u64::from(*active_idx) % count_u64).unwrap_or(0);
            let bar_h = u32::from(rect.height > 1);
            let content_h = rect.height.saturating_sub(bar_h);
            let content_y = match bar_pos {
                TabBarPos::Top => rect.y.saturating_add(bar_h),
                TabBarPos::Bottom => rect.y,
            };
            let content_rect = Rect::new(rect.x, content_y, rect.width, content_h);
            let hidden_rect = Rect::new(rect.x, content_y, 0, 0);
            for (idx, tab) in tabs.iter().enumerate() {
                let is_active = active && idx == active_i;
                let target_rect = if is_active { content_rect } else { hidden_rect };
                solve_inner(&tab.node, target_rect, is_active, depth + 1, out);
            }
        }
    }
}

// The vertical and horizontal passes through this function use a
// symmetric h_/v_ naming convention throughout (v_side_sum /
// h_side_sum, center_v_w / center_h_w, v_weights / h_weights); the
// similarity is the point — each pair is the same computation on the
// other axis.
#[allow(clippy::similar_names)]
fn solve_side_panel(
    sides: &[SideSpec],
    center: &LayoutNode,
    rect: Rect,
    active: bool,
    depth: usize,
    out: &mut Vec<ResolvedSlot>,
) {
    let top_sides: Vec<&SideSpec> = sides.iter().filter(|s| s.pos == SidePos::Top).collect();
    let bot_sides: Vec<&SideSpec> = sides.iter().filter(|s| s.pos == SidePos::Bottom).collect();
    let left_sides: Vec<&SideSpec> = sides.iter().filter(|s| s.pos == SidePos::Left).collect();
    let right_sides: Vec<&SideSpec> = sides.iter().filter(|s| s.pos == SidePos::Right).collect();

    // Vertical allocation: [top_weights..., center_v_weight, bottom_weights...]
    let v_side_sum: u64 = top_sides
        .iter()
        .chain(bot_sides.iter())
        .map(|s| u64::from(s.weight))
        .sum();
    let center_v_w = if v_side_sum < 100 {
        u16::try_from(100 - v_side_sum).unwrap_or(40)
    } else {
        40
    };
    let mut v_weights = Vec::with_capacity(top_sides.len() + 1 + bot_sides.len());
    v_weights.extend(top_sides.iter().map(|s| s.weight));
    v_weights.push(center_v_w);
    v_weights.extend(bot_sides.iter().map(|s| s.weight));
    let v_spans = partition_span(rect.height, &v_weights, v_weights.len());

    let top_count = top_sides.len();
    let top_spans = v_spans.get(..top_count).unwrap_or(&[]);
    let mid_h = v_spans.get(top_count).copied().unwrap_or(0);
    let bot_spans = v_spans.get(top_count + 1..).unwrap_or(&[]);

    // 1. Top slots
    let mut cur_y = rect.y;
    for (side, &h) in top_sides.iter().zip(top_spans.iter()) {
        let r = Rect::new(rect.x, cur_y, rect.width, h);
        solve_inner(&side.node, r, active, depth + 1, out);
        cur_y = cur_y.saturating_add(h);
    }
    let mid_y = cur_y;
    let bot_y_start = mid_y.saturating_add(mid_h);

    // Horizontal allocation inside middle band: [left_weights..., center_h_weight, right_weights...]
    let h_side_sum: u64 = left_sides
        .iter()
        .chain(right_sides.iter())
        .map(|s| u64::from(s.weight))
        .sum();
    let center_h_w = if h_side_sum < 100 {
        u16::try_from(100 - h_side_sum).unwrap_or(40)
    } else {
        40
    };
    let mut h_weights = Vec::with_capacity(left_sides.len() + 1 + right_sides.len());
    h_weights.extend(left_sides.iter().map(|s| s.weight));
    h_weights.push(center_h_w);
    h_weights.extend(right_sides.iter().map(|s| s.weight));
    let h_spans = partition_span(rect.width, &h_weights, h_weights.len());

    let left_count = left_sides.len();
    let left_spans = h_spans.get(..left_count).unwrap_or(&[]);
    let center_w = h_spans.get(left_count).copied().unwrap_or(0);
    let right_spans = h_spans.get(left_count + 1..).unwrap_or(&[]);

    // 2. Left slots
    let mut cur_x = rect.x;
    for (side, &w) in left_sides.iter().zip(left_spans.iter()) {
        let r = Rect::new(cur_x, mid_y, w, mid_h);
        solve_inner(&side.node, r, active, depth + 1, out);
        cur_x = cur_x.saturating_add(w);
    }

    // 3. Center slots
    let center_rect = Rect::new(cur_x, mid_y, center_w, mid_h);
    solve_inner(center, center_rect, active, depth + 1, out);

    // 4. Right slots
    cur_x = cur_x.saturating_add(center_w);
    for (side, &w) in right_sides.iter().zip(right_spans.iter()) {
        let r = Rect::new(cur_x, mid_y, w, mid_h);
        solve_inner(&side.node, r, active, depth + 1, out);
        cur_x = cur_x.saturating_add(w);
    }

    // 5. Bottom slots
    cur_y = bot_y_start;
    for (side, &h) in bot_sides.iter().zip(bot_spans.iter()) {
        let r = Rect::new(rect.x, cur_y, rect.width, h);
        solve_inner(&side.node, r, active, depth + 1, out);
        cur_y = cur_y.saturating_add(h);
    }
}

// =============================================================================
// Hit-Testing & Slot Collection
// =============================================================================

/// Return the first active slot containing point `(x, y)` using overflow-safe
/// interval checks.
#[must_use]
pub fn hit_test(slots: &[ResolvedSlot], x: u32, y: u32) -> Option<&ResolvedSlot> {
    slots.iter().find(|slot| {
        let r = slot.rect;
        slot.active
            && r.width > 0
            && r.height > 0
            && x.checked_sub(r.x).is_some_and(|dx| dx < r.width)
            && y.checked_sub(r.y).is_some_and(|dy| dy < r.height)
    })
}

/// Collect every [`LeafData`] in deterministic pre-order traversal (including
/// inactive tabs), matching `Layout.collect_slots` in `Layout.roc`.
#[must_use]
pub fn collect_slots(node: &LayoutNode) -> Vec<LeafData> {
    let mut out = Vec::new();
    collect_slots_inner(node, 0, &mut out);
    out
}

fn collect_slots_inner(node: &LayoutNode, depth: usize, out: &mut Vec<LeafData>) {
    if depth >= MAX_DEPTH {
        return;
    }
    match node {
        LayoutNode::Leaf(data) => out.push(data.clone()),
        LayoutNode::Split { children, .. } => {
            for child in children {
                collect_slots_inner(child, depth + 1, out);
            }
        }
        LayoutNode::Grid { cells, .. } => {
            for cell in cells {
                collect_slots_inner(cell, depth + 1, out);
            }
        }
        LayoutNode::SidePanel { sides, center } => {
            // Exact `Layout.roc` order: sides in declaration order, then center.
            for side in sides {
                collect_slots_inner(&side.node, depth + 1, out);
            }
            collect_slots_inner(center, depth + 1, out);
        }
        LayoutNode::Tabs { tabs, .. } => {
            for tab in tabs {
                collect_slots_inner(&tab.node, depth + 1, out);
            }
        }
    }
}

// =============================================================================
// Responsive XL / LG / MD / SM Multi-Page Breakpoint Splitter
// =============================================================================

/// Classify pixel width into `XL`/`LG`/`MD`/`SM` (`1280/1024/640`).
#[must_use]
pub const fn breakpoint_px(width_px: u32) -> Breakpoint {
    Breakpoint::from_px(width_px)
}

/// Classify terminal column width into `XL`/`LG`/`MD`/`SM` (`120/90/60`).
#[must_use]
pub const fn breakpoint_cols(cols: u32) -> Breakpoint {
    Breakpoint::from_cols(cols)
}

fn page_from_node(node: LayoutNode, fallback_id: &str, fallback_label: &str) -> PageView {
    let slots = collect_slots(&node);
    if let Some(first) = slots.first() {
        let id = if first.slot_id.is_empty() {
            fallback_id.to_owned()
        } else {
            first.slot_id.clone()
        };
        let label = if first.title.is_empty() {
            fallback_label.to_owned()
        } else {
            first.title.clone()
        };
        PageView {
            id,
            label,
            root: node,
        }
    } else {
        PageView {
            id: fallback_id.to_owned(),
            label: fallback_label.to_owned(),
            root: node,
        }
    }
}

/// Split a [`LayoutNode`] into 1 or more switchable pages for `bp`, preserving
/// every `slot_id` and `session_id` verbatim across breakpoint transitions.
#[must_use]
pub fn split_for_breakpoint(node: &LayoutNode, bp: Breakpoint) -> Vec<PageView> {
    match bp {
        Breakpoint::XL => vec![PageView {
            id: "workspace".to_owned(),
            label: "Workspace".to_owned(),
            root: node.clone(),
        }],
        Breakpoint::LG => split_lg(node),
        Breakpoint::MD => split_md(node),
        Breakpoint::SM => split_sm(node),
    }
}

fn split_lg(node: &LayoutNode) -> Vec<PageView> {
    if let LayoutNode::SidePanel { sides, center } = node {
        let right_collapsible: Vec<&SideSpec> = sides
            .iter()
            .filter(|s| s.pos == SidePos::Right && s.collapsible)
            .collect();
        if !right_collapsible.is_empty() {
            let kept: Vec<SideSpec> = sides
                .iter()
                .filter(|s| !(s.pos == SidePos::Right && s.collapsible))
                .cloned()
                .collect();
            let primary = LayoutNode::SidePanel {
                sides: kept,
                center: center.clone(),
            };
            let mut pages = Vec::with_capacity(1 + right_collapsible.len());
            pages.push(PageView {
                id: "workspace".to_owned(),
                label: "Workspace".to_owned(),
                root: primary,
            });
            for side in right_collapsible {
                pages.push(page_from_node(side.node.clone(), "drawer", "Drawer"));
            }
            return pages;
        }
    }
    vec![PageView {
        id: "workspace".to_owned(),
        label: "Workspace".to_owned(),
        root: node.clone(),
    }]
}

fn split_md(node: &LayoutNode) -> Vec<PageView> {
    match node {
        LayoutNode::SidePanel { sides, center } => {
            let top_bottom: Vec<SideSpec> = sides
                .iter()
                .filter(|s| matches!(s.pos, SidePos::Top | SidePos::Bottom))
                .cloned()
                .collect();
            let left_right: Vec<&SideSpec> = sides
                .iter()
                .filter(|s| matches!(s.pos, SidePos::Left | SidePos::Right))
                .collect();
            let main_root = if top_bottom.is_empty() {
                (**center).clone()
            } else {
                LayoutNode::SidePanel {
                    sides: top_bottom,
                    center: center.clone(),
                }
            };
            let main_meta = page_from_node((**center).clone(), "workspace", "Workspace");
            let mut pages = Vec::with_capacity(1 + left_right.len());
            pages.push(PageView {
                id: main_meta.id,
                label: main_meta.label,
                root: main_root,
            });
            for side in left_right {
                pages.push(page_from_node(side.node.clone(), "panel", "Panel"));
            }
            pages
        }
        LayoutNode::Grid { .. } => {
            let leaves = collect_slots(node);
            if leaves.len() <= 2 {
                return vec![PageView {
                    id: "workspace".to_owned(),
                    label: "Workspace".to_owned(),
                    root: node.clone(),
                }];
            }
            let half = leaves.len() / 2;
            let (first_half, second_half) = leaves.split_at(half);
            vec![
                PageView {
                    id: "page_1".to_owned(),
                    label: "Page 1".to_owned(),
                    root: LayoutNode::Split {
                        dir: SplitDir::Vertical,
                        weights: vec![1; first_half.len()],
                        children: first_half.iter().cloned().map(LayoutNode::Leaf).collect(),
                    },
                },
                PageView {
                    id: "page_2".to_owned(),
                    label: "Page 2".to_owned(),
                    root: LayoutNode::Split {
                        dir: SplitDir::Vertical,
                        weights: vec![1; second_half.len()],
                        children: second_half.iter().cloned().map(LayoutNode::Leaf).collect(),
                    },
                },
            ]
        }
        _ => vec![PageView {
            id: "workspace".to_owned(),
            label: "Workspace".to_owned(),
            root: node.clone(),
        }],
    }
}

fn split_sm(node: &LayoutNode) -> Vec<PageView> {
    if let LayoutNode::SidePanel { sides, center } = node {
        let mut pages = Vec::with_capacity(1 + sides.len());
        pages.push(page_from_node((**center).clone(), "center", "Main"));
        for side in sides.iter().filter(|s| s.pos == SidePos::Left) {
            pages.push(page_from_node(side.node.clone(), "left", "Left"));
        }
        for side in sides.iter().filter(|s| s.pos == SidePos::Right) {
            pages.push(page_from_node(side.node.clone(), "right", "Right"));
        }
        for side in sides.iter().filter(|s| s.pos == SidePos::Bottom) {
            pages.push(page_from_node(side.node.clone(), "bottom", "Apps/BG"));
        }
        for side in sides.iter().filter(|s| s.pos == SidePos::Top) {
            pages.push(page_from_node(side.node.clone(), "top", "Top"));
        }
        return pages;
    }

    let leaves = collect_slots(node);
    if leaves.is_empty() {
        return vec![PageView {
            id: "workspace".to_owned(),
            label: "Workspace".to_owned(),
            root: node.clone(),
        }];
    }
    leaves
        .into_iter()
        .map(|lf| {
            let label = if lf.title.is_empty() {
                lf.slot_id.clone()
            } else {
                lf.title.clone()
            };
            PageView {
                id: lf.slot_id.clone(),
                label,
                root: LayoutNode::Leaf(lf),
            }
        })
        .collect()
}

// =============================================================================
// Checked Tagged JSON Encode & Decode (Exact `Layout.roc` Parity + #6520 Gate)
// =============================================================================

/// Encode a [`LayoutNode`] into canonical compact JSON matching `Layout.encode`
/// in `Layout.roc` byte-for-byte.
#[must_use]
pub fn encode(node: &LayoutNode) -> String {
    let mut out = String::new();
    encode_inner(node, 0, &mut out);
    out
}

fn push_json_str(out: &mut String, s: &str) {
    if let Ok(quoted) = serde_json::to_string(s) {
        out.push_str(&quoted);
    } else {
        out.push_str("\"\"");
    }
}

fn encode_u16_array(out: &mut String, values: &[u16]) {
    out.push('[');
    for (idx, val) in values.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        let _ = write!(out, "{val}");
    }
    out.push(']');
}

fn encode_inner(node: &LayoutNode, depth: usize, out: &mut String) {
    if depth >= MAX_DEPTH {
        out.push_str(
            r#"{"kind":"leaf","slot_id":"","app_id":"","session_id":"","title":"","min_w":0,"min_h":0,"mode":"embed"}"#,
        );
        return;
    }
    match node {
        LayoutNode::Leaf(d) => {
            out.push_str(r#"{"kind":"leaf","slot_id":"#);
            push_json_str(out, &d.slot_id);
            out.push_str(r#","app_id":"#);
            push_json_str(out, &d.app_id);
            out.push_str(r#","session_id":"#);
            push_json_str(out, &d.session_id);
            out.push_str(r#","title":"#);
            push_json_str(out, &d.title);
            let _ = write!(out, r#","min_w":{},"min_h":{},"mode":"#, d.min_w, d.min_h);
            push_json_str(out, d.mode.as_str());
            out.push('}');
        }
        LayoutNode::Split {
            dir,
            weights,
            children,
        } => {
            out.push_str(r#"{"kind":"split","dir":"#);
            push_json_str(out, dir.as_str());
            out.push_str(r#","weights":"#);
            encode_u16_array(out, weights);
            out.push_str(r#","children":["#);
            for (idx, child) in children.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                encode_inner(child, depth + 1, out);
            }
            out.push_str("]}");
        }
        LayoutNode::Grid { cols, rows, cells } => {
            out.push_str(r#"{"kind":"grid","cols":"#);
            encode_u16_array(out, cols);
            out.push_str(r#","rows":"#);
            encode_u16_array(out, rows);
            out.push_str(r#","cells":["#);
            for (idx, cell) in cells.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                encode_inner(cell, depth + 1, out);
            }
            out.push_str("]}");
        }
        LayoutNode::SidePanel { sides, center } => {
            out.push_str(r#"{"kind":"side_panel","sides":["#);
            for (idx, side) in sides.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                out.push_str(r#"{"pos":"#);
                push_json_str(out, side.pos.as_str());
                let coll = if side.collapsible { "true" } else { "false" };
                let _ = write!(
                    out,
                    r#","weight":{},"collapsible":{coll},"node":"#,
                    side.weight
                );
                encode_inner(&side.node, depth + 1, out);
                out.push('}');
            }
            out.push_str(r#"],"center":"#);
            encode_inner(center, depth + 1, out);
            out.push('}');
        }
        LayoutNode::Tabs {
            bar_pos,
            active_idx,
            tabs,
        } => {
            out.push_str(r#"{"kind":"tabs","bar_pos":"#);
            push_json_str(out, bar_pos.as_str());
            let _ = write!(out, r#","active_idx":{active_idx},"tabs":["#);
            for (idx, tab) in tabs.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                out.push_str(r#"{"id":"#);
                push_json_str(out, &tab.id);
                out.push_str(r#","label":"#);
                push_json_str(out, &tab.label);
                out.push_str(r#","badge":"#);
                push_json_str(out, &tab.badge);
                out.push_str(r#","node":"#);
                encode_inner(&tab.node, depth + 1, out);
                out.push('}');
            }
            out.push_str("]}");
        }
    }
}

/// Decode a tagged JSON string into a [`LayoutNode`] via the checked
/// duplicate-key gate ([`parse_json_without_duplicate_keys`]) with strict
/// `u16`/`u32` bounds and [`MAX_DEPTH`] recursion limiting.
pub fn decode(text: &str) -> Result<LayoutNode, LayoutError> {
    let value = parse_json_without_duplicate_keys(text).map_err(|err| {
        let msg = err.to_string();
        if msg.contains("recursion limit exceeded") {
            LayoutError::MaxDepthExceeded
        } else {
            LayoutError::InvalidJson(msg)
        }
    })?;
    decode_value(&value, 0)
}

fn require_obj<'a>(
    val: &'a Value,
    context: &str,
) -> Result<&'a serde_json::Map<String, Value>, LayoutError> {
    val.as_object()
        .ok_or_else(|| LayoutError::InvalidJson(format!("{context} must be a JSON object")))
}

fn require_str<'a>(
    obj: &'a serde_json::Map<String, Value>,
    key: &str,
) -> Result<&'a str, LayoutError> {
    obj.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| LayoutError::InvalidJson(format!("missing or non-string field {key:?}")))
}

fn optional_str(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    default: &str,
) -> Result<String, LayoutError> {
    match obj.get(key) {
        None => Ok(default.to_owned()),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(_) => Err(LayoutError::InvalidJson(format!(
            "field {key:?} must be a string"
        ))),
    }
}

fn optional_bool(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    default: bool,
) -> Result<bool, LayoutError> {
    match obj.get(key) {
        None => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(LayoutError::InvalidJson(format!(
            "field {key:?} must be a boolean"
        ))),
    }
}

fn optional_u32(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    default: u32,
) -> Result<u32, LayoutError> {
    match obj.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| {
                LayoutError::InvalidJson(format!("field {key:?} must be a u32 integer"))
            }),
    }
}

fn optional_u16(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    default: u16,
) -> Result<u16, LayoutError> {
    match obj.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_u64()
            .and_then(|n| u16::try_from(n).ok())
            .ok_or_else(|| {
                LayoutError::InvalidJson(format!("field {key:?} must be a u16 integer"))
            }),
    }
}

fn require_arr<'a>(
    obj: &'a serde_json::Map<String, Value>,
    key: &str,
) -> Result<&'a [Value], LayoutError> {
    obj.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| LayoutError::InvalidJson(format!("missing or non-array field {key:?}")))
}

fn require_u16_list(
    obj: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<Vec<u16>, LayoutError> {
    let arr = require_arr(obj, key)?;
    let mut out = Vec::with_capacity(arr.len());
    for elem in arr {
        let n = elem
            .as_u64()
            .and_then(|v| u16::try_from(v).ok())
            .ok_or_else(|| {
                LayoutError::InvalidJson(format!("array {key:?} entries must be u16 integers"))
            })?;
        out.push(n);
    }
    Ok(out)
}

fn decode_value(val: &Value, depth: usize) -> Result<LayoutNode, LayoutError> {
    if depth >= MAX_DEPTH {
        return Err(LayoutError::MaxDepthExceeded);
    }
    let obj = require_obj(val, "layout node")?;
    let kind = require_str(obj, "kind")?;
    match kind {
        "leaf" => {
            let slot_id = require_str(obj, "slot_id")?.to_owned();
            let app_id = optional_str(obj, "app_id", "")?;
            let session_id = optional_str(obj, "session_id", "")?;
            let title = optional_str(obj, "title", "")?;
            let min_w = optional_u32(obj, "min_w", 0)?;
            let min_h = optional_u32(obj, "min_h", 0)?;
            let mode_str = optional_str(obj, "mode", "embed")?;
            let mode = EmbedMode::parse_strict(&mode_str)?;
            Ok(LayoutNode::Leaf(LeafData {
                slot_id,
                app_id,
                session_id,
                title,
                min_w,
                min_h,
                mode,
            }))
        }
        "split" => {
            let dir = SplitDir::parse_strict(require_str(obj, "dir")?)?;
            let weights = require_u16_list(obj, "weights")?;
            let raw_children = require_arr(obj, "children")?;
            let mut children = Vec::with_capacity(raw_children.len());
            for child in raw_children {
                children.push(decode_value(child, depth + 1)?);
            }
            Ok(LayoutNode::Split {
                dir,
                weights,
                children,
            })
        }
        "grid" => {
            let cols = require_u16_list(obj, "cols")?;
            let rows = require_u16_list(obj, "rows")?;
            let raw_cells = require_arr(obj, "cells")?;
            let mut cells = Vec::with_capacity(raw_cells.len());
            for cell in raw_cells {
                cells.push(decode_value(cell, depth + 1)?);
            }
            Ok(LayoutNode::Grid { cols, rows, cells })
        }
        "side_panel" => {
            let raw_sides = require_arr(obj, "sides")?;
            let mut sides = Vec::with_capacity(raw_sides.len());
            for raw_side in raw_sides {
                let s_obj = require_obj(raw_side, "side spec")?;
                let pos = SidePos::parse_strict(require_str(s_obj, "pos")?)?;
                let weight = optional_u16(s_obj, "weight", 20)?;
                let collapsible = optional_bool(s_obj, "collapsible", false)?;
                let node_val = s_obj.get("node").ok_or_else(|| {
                    LayoutError::InvalidJson("side spec missing \"node\"".to_owned())
                })?;
                let node = decode_value(node_val, depth + 1)?;
                sides.push(SideSpec {
                    pos,
                    weight,
                    collapsible,
                    node,
                });
            }
            let center_val = obj.get("center").ok_or_else(|| {
                LayoutError::InvalidJson("side_panel missing \"center\"".to_owned())
            })?;
            let center = Box::new(decode_value(center_val, depth + 1)?);
            Ok(LayoutNode::SidePanel { sides, center })
        }
        "tabs" => {
            let bar_pos_str = optional_str(obj, "bar_pos", "top")?;
            let bar_pos = TabBarPos::parse_strict(&bar_pos_str)?;
            let active_idx = optional_u32(obj, "active_idx", 0)?;
            let raw_tabs = require_arr(obj, "tabs")?;
            let mut tabs = Vec::with_capacity(raw_tabs.len());
            for raw_tab in raw_tabs {
                let t_obj = require_obj(raw_tab, "tab spec")?;
                let id = require_str(t_obj, "id")?.to_owned();
                let label = optional_str(t_obj, "label", &id)?;
                let badge = optional_str(t_obj, "badge", "")?;
                let node_val = t_obj.get("node").ok_or_else(|| {
                    LayoutError::InvalidJson("tab spec missing \"node\"".to_owned())
                })?;
                let node = decode_value(node_val, depth + 1)?;
                tabs.push(TabSpec {
                    id,
                    label,
                    badge,
                    node,
                });
            }
            Ok(LayoutNode::Tabs {
                bar_pos,
                active_idx,
                tabs,
            })
        }
        other => Err(LayoutError::InvalidJson(format!(
            "unknown layout node kind {other:?}"
        ))),
    }
}

// =============================================================================
// Tier 0-3 Layout Introspection Ladder & Redaction Filter (`embed.mjs` Parity)
// =============================================================================

/// Four-tier layout introspection escalation ladder.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum IntrospectionTier {
    /// Tier 0 (`layout.self`, Pure): own session/slot metadata only.
    SelfOnly = 0,
    /// Tier 1 (`layout.inspect.page`, Impure/AmbientRead): foreground slots on requester's page.
    Page = 1,
    /// Tier 2 (`layout.inspect.pages`, Impure/AmbientRead): foreground slots across all pages.
    Pages = 2,
    /// Tier 3 (`layout.inspect.background`, Impure/AmbientRead, sensor-like excluded from `*`):
    /// foreground pages plus backgrounded, detached, and escalated sessions with telemetry.
    Background = 3,
}

impl IntrospectionTier {
    /// Numeric tier level (`0..=3`).
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// Parse numeric tier level (`0..=3`).
    #[must_use]
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::SelfOnly),
            1 => Some(Self::Page),
            2 => Some(Self::Pages),
            3 => Some(Self::Background),
            _ => None,
        }
    }

    /// Minimum capability name required to query this tier.
    #[must_use]
    pub const fn required_cap(self) -> &'static str {
        match self {
            Self::SelfOnly => CAP_LAYOUT_SELF,
            Self::Page => CAP_LAYOUT_INSPECT_PAGE,
            Self::Pages => CAP_LAYOUT_INSPECT_PAGES,
            Self::Background => CAP_LAYOUT_INSPECT_BACKGROUND,
        }
    }
}

fn has_control_char(s: &str) -> bool {
    s.chars()
        .any(|c| c <= '\u{001F}' || ('\u{007F}'..='\u{009F}').contains(&c))
}

/// Compute the highest [`IntrospectionTier`] authorized by `granted_caps`, or
/// `None` if not even `layout.self` is granted (fail-closed).
///
/// Enforces the subsumption ladder
/// `layout.self ≼ layout.inspect.page ≼ layout.inspect.pages ≼ layout.inspect.background`
/// and sensor-like wildcard exclusion: `"*"` grants up to Tier 2 (`Pages`) and
/// NEVER satisfies Tier 3 (`layout.inspect.background`).
#[must_use]
pub fn max_granted_tier<'a>(
    granted_caps: impl IntoIterator<Item = &'a str>,
) -> Option<IntrospectionTier> {
    let mut has_star = false;
    let mut has_bg = false;
    let mut has_pages = false;
    let mut has_page = false;
    let mut has_self = false;

    for raw in granted_caps {
        if has_control_char(raw) {
            continue;
        }
        match raw.trim() {
            "*" => has_star = true,
            CAP_LAYOUT_INSPECT_BACKGROUND => has_bg = true,
            CAP_LAYOUT_INSPECT_PAGES => has_pages = true,
            CAP_LAYOUT_INSPECT_PAGE => has_page = true,
            CAP_LAYOUT_SELF => has_self = true,
            _ => {}
        }
    }

    if has_bg {
        Some(IntrospectionTier::Background)
    } else if has_pages || has_star {
        Some(IntrospectionTier::Pages)
    } else if has_page {
        Some(IntrospectionTier::Page)
    } else if has_self {
        Some(IntrospectionTier::SelfOnly)
    } else {
        None
    }
}

/// Check whether `granted_caps` authorizes `tier`.
#[must_use]
pub fn tier_allowed<'a>(
    tier: IntrospectionTier,
    granted_caps: impl IntoIterator<Item = &'a str>,
) -> bool {
    max_granted_tier(granted_caps).is_some_and(|max_tier| max_tier >= tier)
}

/// Lifecycle state of a session managed by the host `SessionPool`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    /// Mounted and visible on an active page.
    Foreground,
    /// Running live in the background (page switched or minimized).
    Background,
    /// The part's world faulted (design #21484): the slot, rect and
    /// lease are kept, the host draws a placeholder, and the session
    /// stays `Faulted` until an explicit restart. Introspection
    /// reports it at the same tier it would have if live.
    Faulted,
    /// Detached from any layout slot while kept alive in `SessionPool`.
    Detached,
    /// Permanently terminated; never exposed in foreground or background lists.
    Destroyed,
}

/// Host-side opaque session descriptor fed into the Tier 0-3 redaction filter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionDescriptor {
    /// Opaque `SessionPool` session identifier.
    pub session_id: String,
    /// Hosted app identifier.
    pub app_id: String,
    /// Current layout slot identifier, if mounted.
    pub slot_id: Option<String>,
    /// Page identifier hosting this session.
    pub page_id: String,
    /// Current lifecycle status.
    pub status: SessionStatus,
    /// Containment vs integration mode.
    pub mode: EmbedMode,
    /// Last resolved slot rectangle.
    pub rect: Rect,
    /// Whether this slot currently holds input focus.
    pub focused: bool,
    /// Whether this session runs under a structurally pure profile.
    pub is_pure: bool,
    /// Tier 3 telemetry: total update/render ticks executed.
    pub tick_count: u64,
    /// Tier 3 telemetry: monotonic or Unix timestamp of last activity.
    pub last_active_at: u64,
    /// Tier 3 telemetry: whether the session holds escalated privileges.
    pub escalated: bool,
}

impl SessionDescriptor {
    /// Project this descriptor to a [`RedactedSessionInfo`], stripping Tier 3
    /// telemetry fields whenever `include_tier3_fields` is `false`.
    #[must_use]
    pub fn to_redacted(&self, include_tier3_fields: bool) -> RedactedSessionInfo {
        RedactedSessionInfo {
            session_id: self.session_id.clone(),
            app_id: self.app_id.clone(),
            slot_id: self.slot_id.clone(),
            page_id: self.page_id.clone(),
            status: self.status,
            mode: self.mode,
            rect: self.rect,
            focused: self.focused,
            is_pure: self.is_pure,
            tick_count: include_tier3_fields.then_some(self.tick_count),
            last_active_at: include_tier3_fields.then_some(self.last_active_at),
            escalated: include_tier3_fields.then_some(self.escalated),
        }
    }
}

/// Redacted opaque session descriptor returned to an inspecting app.
///
/// Tier 3 fields (`tick_count`, `last_active_at`, `escalated`) are `None` and
/// omitted from serialized JSON for Tiers 0, 1, and 2 (even on `self_session`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedactedSessionInfo {
    /// Opaque `SessionPool` session identifier.
    pub session_id: String,
    /// Hosted app identifier.
    pub app_id: String,
    /// Current layout slot identifier, if mounted.
    pub slot_id: Option<String>,
    /// Page identifier hosting this session.
    pub page_id: String,
    /// Current lifecycle status.
    pub status: SessionStatus,
    /// Containment vs integration mode.
    pub mode: EmbedMode,
    /// Last resolved slot rectangle.
    pub rect: Rect,
    /// Whether this slot currently holds input focus.
    pub focused: bool,
    /// Whether this session runs under a structurally pure profile.
    pub is_pure: bool,
    /// Tier 3 only: total ticks executed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tick_count: Option<u64>,
    /// Tier 3 only: timestamp of last activity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_active_at: Option<u64>,
    /// Tier 3 only: whether the session holds escalated privileges.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub escalated: Option<bool>,
}

/// Redacted introspection snapshot returned by [`filter_sessions_for_tier`]
/// and [`inspect_sessions`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntrospectionView {
    /// Applied introspection tier.
    pub tier: IntrospectionTier,
    /// Requester's own session descriptor (if present), redacted for `tier`.
    #[serde(rename = "self", skip_serializing_if = "Option::is_none")]
    pub self_session: Option<RedactedSessionInfo>,
    /// Requester's page identifier (Tier 1 only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_id: Option<String>,
    /// Foreground slots on the requester's page (Tier 1 only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slots: Option<Vec<RedactedSessionInfo>>,
    /// Foreground sessions grouped deterministically by `page_id` (Tiers 2 and 3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pages: Option<BTreeMap<String, Vec<RedactedSessionInfo>>>,
    /// Backgrounded and detached sessions (Tier 3 only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Vec<RedactedSessionInfo>>,
    /// Non-destroyed escalated sessions (Tier 3 only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub escalated: Option<Vec<RedactedSessionInfo>>,
}

/// Redact `sessions` down to the exact fields permitted at `tier` for
/// `requester_session_id` (matching `WasmSessionPool.inspect` in `embed.mjs`).
#[must_use]
pub fn filter_sessions_for_tier(
    tier: IntrospectionTier,
    requester_session_id: &str,
    sessions: &[SessionDescriptor],
) -> IntrospectionView {
    let include_tier3 = tier == IntrospectionTier::Background;
    let self_raw = sessions
        .iter()
        .find(|s| s.session_id == requester_session_id);
    let self_session = self_raw.map(|s| s.to_redacted(include_tier3));

    match tier {
        IntrospectionTier::SelfOnly => IntrospectionView {
            tier,
            self_session,
            page_id: None,
            slots: None,
            pages: None,
            background: None,
            escalated: None,
        },
        IntrospectionTier::Page => {
            let requester_page = self_raw.map_or("default", |s| s.page_id.as_str());
            let slots = sessions
                .iter()
                .filter(|s| {
                    matches!(s.status, SessionStatus::Foreground | SessionStatus::Faulted)
                        && s.page_id == requester_page
                })
                .map(|s| s.to_redacted(false))
                .collect();
            IntrospectionView {
                tier,
                self_session,
                page_id: Some(requester_page.to_owned()),
                slots: Some(slots),
                pages: None,
                background: None,
                escalated: None,
            }
        }
        IntrospectionTier::Pages => {
            let mut pages: BTreeMap<String, Vec<RedactedSessionInfo>> = BTreeMap::new();
            for s in sessions
                .iter()
                .filter(|s| matches!(s.status, SessionStatus::Foreground | SessionStatus::Faulted))
            {
                pages
                    .entry(s.page_id.clone())
                    .or_default()
                    .push(s.to_redacted(false));
            }
            IntrospectionView {
                tier,
                self_session,
                page_id: None,
                slots: None,
                pages: Some(pages),
                background: None,
                escalated: None,
            }
        }
        IntrospectionTier::Background => {
            let mut pages: BTreeMap<String, Vec<RedactedSessionInfo>> = BTreeMap::new();
            let mut background = Vec::new();
            let mut escalated = Vec::new();
            for s in sessions {
                if s.status == SessionStatus::Destroyed {
                    continue;
                }
                let info = s.to_redacted(true);
                match s.status {
                    SessionStatus::Foreground | SessionStatus::Faulted => {
                        pages
                            .entry(s.page_id.clone())
                            .or_default()
                            .push(info.clone());
                    }
                    SessionStatus::Background | SessionStatus::Detached => {
                        background.push(info.clone());
                    }
                    SessionStatus::Destroyed => {}
                }
                if s.escalated {
                    escalated.push(info);
                }
            }
            IntrospectionView {
                tier,
                self_session,
                page_id: None,
                slots: None,
                pages: Some(pages),
                background: Some(background),
                escalated: Some(escalated),
            }
        }
    }
}

/// Gate `requested_tier` against `granted_caps` (failing closed with
/// [`LayoutError::IntrospectionDenied`] if unauthorized) and return the
/// redacted [`IntrospectionView`].
pub fn inspect_sessions<'a>(
    requested_tier: IntrospectionTier,
    granted_caps: impl IntoIterator<Item = &'a str>,
    requester_session_id: &str,
    sessions: &[SessionDescriptor],
) -> Result<IntrospectionView, LayoutError> {
    if !tier_allowed(requested_tier, granted_caps) {
        return Err(LayoutError::IntrospectionDenied {
            tier: requested_tier,
            required_cap: requested_tier.required_cap(),
        });
    }
    Ok(filter_sessions_for_tier(
        requested_tier,
        requester_session_id,
        sessions,
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn all_twelve_presets_and_alias_resolve_and_roundtrip_json() {
        assert_eq!(PRESET_NAMES.len(), 12);
        for name in PRESET_NAMES {
            let node = preset(name).unwrap();
            let encoded = encode(&node);
            let decoded = decode(&encoded).unwrap();
            assert_eq!(decoded, node, "preset {name}");
            assert_eq!(encode(&decoded), encoded, "canonical JSON {name}");
            // Also verify serde_json::to_string matches encode byte-for-byte.
            assert_eq!(serde_json::to_string(&node).unwrap(), encoded, "{name}");
        }
        assert_eq!(preset("id-default-home").unwrap(), preset_id_default_home());
        assert_eq!(
            preset("nonexistent"),
            Err(LayoutError::UnknownPreset("nonexistent".to_owned()))
        );
    }

    #[test]
    fn deterministic_solver_tiles_uneven_dimensions_without_gaps_or_overflows() {
        // Matches Layout.roc expect on thirds_h 101x37 -> 34, 34, 33
        let slots = solve(&preset_thirds_h(), Rect::new(0, 0, 101, 37));
        assert_eq!(slots.len(), 3);
        assert_eq!(slots[0].rect, Rect::new(0, 0, 34, 37));
        assert_eq!(slots[1].rect, Rect::new(34, 0, 34, 37));
        assert_eq!(slots[2].rect, Rect::new(68, 0, 33, 37));

        // 2x2 quarters tiles 100x50 at (10,20) with exact area 5000
        let q = solve(&preset_quarters(), Rect::new(10, 20, 100, 50));
        assert_eq!(q.len(), 4);
        let q_area: u64 = q
            .iter()
            .map(|s| u64::from(s.rect.width) * u64::from(s.rect.height))
            .sum();
        assert_eq!(q_area, 5000);

        // 1m3 (4 slots) & 2m3 (5 slots) tile 100x60 completely
        for (name, expected_len) in [("1m3", 4usize), ("2m3", 5usize)] {
            let s = solve(&preset(name).unwrap(), Rect::new(0, 0, 100, 60));
            assert_eq!(s.len(), expected_len, "{name}");
            let area: u64 = s
                .iter()
                .map(|sl| u64::from(sl.rect.width) * u64::from(sl.rect.height))
                .sum();
            assert_eq!(area, 6000, "{name}");
        }

        // Zero weights and zero dimensions never divide by zero or panic
        let zero_w = LayoutNode::Split {
            dir: SplitDir::Horizontal,
            weights: vec![0, 0],
            children: vec![
                LayoutNode::leaf("a", "", "", "A"),
                LayoutNode::leaf("b", "", "", "B"),
            ],
        };
        let s1 = solve(&zero_w, Rect::new(0, 0, 10, 5));
        assert_eq!(s1[0].rect.width + s1[1].rect.width, 10);
        let s2 = solve(&zero_w, Rect::new(0, 0, 0, 0));
        assert_eq!(s2.len(), 2);
    }

    #[test]
    fn side_panel_clamps_excessive_weights_and_hit_tests_default_home() {
        let heavy = LayoutNode::SidePanel {
            sides: vec![
                SideSpec {
                    pos: SidePos::Left,
                    weight: 80,
                    collapsible: true,
                    node: LayoutNode::leaf("l", "", "", "L"),
                },
                SideSpec {
                    pos: SidePos::Right,
                    weight: 80,
                    collapsible: true,
                    node: LayoutNode::leaf("r", "", "", "R"),
                },
                SideSpec {
                    pos: SidePos::Top,
                    weight: 80,
                    collapsible: true,
                    node: LayoutNode::leaf("t", "", "", "T"),
                },
                SideSpec {
                    pos: SidePos::Bottom,
                    weight: 80,
                    collapsible: true,
                    node: LayoutNode::leaf("b", "", "", "B"),
                },
            ],
            center: Box::new(LayoutNode::leaf("c", "", "", "C")),
        };
        let slots = solve(&heavy, Rect::new(0, 0, 100, 100));
        assert_eq!(slots.len(), 5);
        let area: u64 = slots
            .iter()
            .map(|s| u64::from(s.rect.width) * u64::from(s.rect.height))
            .sum();
        assert_eq!(area, 10_000);
        assert!(
            slots
                .iter()
                .all(|s| s.rect.x + s.rect.width <= 100 && s.rect.y + s.rect.height <= 100)
        );

        let home = solve(&preset_id_default_home(), Rect::new(0, 0, 1280, 800));
        assert_eq!(hit_test(&home, 640, 400).unwrap().slot_id, "explore_graph");
        assert_eq!(hit_test(&home, 640, 5).unwrap().slot_id, "qotd");
        assert_eq!(hit_test(&home, 20, 400).unwrap().slot_id, "stream");
        assert_eq!(hit_test(&home, 1260, 400).unwrap().slot_id, "discover");
        assert!(hit_test(&home, 2000, 2000).is_none());
    }

    #[test]
    fn tabs_activates_only_active_idx_while_collect_slots_keeps_all_tabs() {
        let tabbed = preset_tabbed();
        let slots = solve(&tabbed, Rect::new(0, 0, 80, 24));
        let all = collect_slots(&tabbed);
        assert_eq!(all.len(), 3);
        assert_eq!(slots.iter().filter(|s| s.active).count(), 1);
        let hit = hit_test(&slots, 10, 5).unwrap();
        assert_eq!(hit.slot_id, "tab_1");
        assert_eq!(hit.rect, Rect::new(0, 1, 80, 23));
    }

    #[test]
    fn breakpoints_and_sm_five_page_split_preserve_every_session() {
        assert_eq!(breakpoint_px(1280), Breakpoint::XL);
        assert_eq!(breakpoint_px(1024), Breakpoint::LG);
        assert_eq!(breakpoint_px(640), Breakpoint::MD);
        assert_eq!(breakpoint_px(639), Breakpoint::SM);
        assert_eq!(breakpoint_cols(120), Breakpoint::XL);
        assert_eq!(breakpoint_cols(90), Breakpoint::LG);
        assert_eq!(breakpoint_cols(60), Breakpoint::MD);
        assert_eq!(breakpoint_cols(59), Breakpoint::SM);

        let home = preset_id_default_home();
        let orig = collect_slots(&home);

        let xl = split_for_breakpoint(&home, Breakpoint::XL);
        assert_eq!(xl.len(), 1);

        let lg = split_for_breakpoint(&home, Breakpoint::LG);
        assert_eq!(
            lg.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            vec!["workspace", "discover"]
        );

        let md = split_for_breakpoint(&home, Breakpoint::MD);
        assert_eq!(
            md.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            vec!["explore_graph", "stream", "discover"]
        );

        let sm = split_for_breakpoint(&home, Breakpoint::SM);
        assert_eq!(
            sm.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            vec!["explore_graph", "stream", "discover", "apps", "qotd"]
        );
        assert_eq!(
            sm.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(),
            vec!["Explore+Graph", "Stream", "Discover", "Apps/BG", "QOTD"]
        );

        for bp in [
            Breakpoint::XL,
            Breakpoint::LG,
            Breakpoint::MD,
            Breakpoint::SM,
        ] {
            let pages = split_for_breakpoint(&home, bp);
            let found: Vec<LeafData> = pages.iter().flat_map(|p| collect_slots(&p.root)).collect();
            for s in &orig {
                assert!(
                    found
                        .iter()
                        .any(|f| f.slot_id == s.slot_id && f.session_id == s.session_id),
                    "lost slot {} at {:?}",
                    s.slot_id,
                    bp
                );
            }
        }
    }

    #[test]
    fn decode_enforces_duplicate_keys_bounds_defaults_and_max_depth() {
        // Duplicate keys rejected at root and nested levels (#6520)
        assert!(decode(r#"{"kind":"leaf","slot_id":"a","slot_id":"b"}"#).is_err());

        // Malformed JSON, trailing garbage, unknown kind, trailing commas rejected
        assert!(decode("{not json").is_err());
        assert!(decode(r#"{"kind":"bogus"}"#).is_err());
        assert!(decode(r#"{"kind":"leaf","slot_id":"x"} trailing"#).is_err());
        assert!(decode(r#"{"kind":"leaf","slot_id":"x",}"#).is_err());
        assert!(decode(r#"{"kind":"split","dir":"h","weights":[1,2,],"children":[]}"#).is_err());

        // Out-of-range u16/u32 and wrong types rejected
        assert!(decode(r#"{"kind":"leaf","slot_id":"x","min_w":4294967296}"#).is_err());
        assert!(decode(r#"{"kind":"leaf","slot_id":"x","min_w":-1}"#).is_err());
        assert!(decode(r#"{"kind":"leaf","slot_id":"x","min_h":"nope"}"#).is_err());
        assert!(decode(r#"{"kind":"tabs","active_idx":4294967296,"tabs":[]}"#).is_err());
        assert!(decode(r#"{"kind":"tabs","active_idx":-1,"tabs":[]}"#).is_err());
        assert!(decode(r#"{"kind":"side_panel","sides":[{"pos":"left","weight":65536,"node":{"kind":"leaf","slot_id":"l"}}],"center":{"kind":"leaf","slot_id":"c"}}"#).is_err());
        assert!(decode(r#"{"kind":"side_panel","sides":[{"pos":"left","weight":-1,"node":{"kind":"leaf","slot_id":"l"}}],"center":{"kind":"leaf","slot_id":"c"}}"#).is_err());
        assert!(decode(r#"{"kind":"side_panel","sides":[{"pos":"left","weight":"bad","node":{"kind":"leaf","slot_id":"l"}}],"center":{"kind":"leaf","slot_id":"c"}}"#).is_err());

        // Unpaired UTF-16 surrogates rejected; valid surrogate pairs decode cleanly
        assert!(decode(r#"{"kind":"leaf","slot_id":"\uD800"}"#).is_err());
        assert!(decode(r#"{"kind":"leaf","slot_id":"\uDFFF"}"#).is_err());
        let rocket = decode(r#"{"kind":"leaf","slot_id":"\uD83D\uDE80"}"#).unwrap();
        assert!(matches!(rocket, LayoutNode::Leaf(ref d) if d.slot_id == "🚀"));

        // Optional defaults match Layout.roc: side weight=20, tab label=id, dir aliases
        let sp = decode(r#"{"kind":"side_panel","sides":[{"pos":"left","node":{"kind":"leaf","slot_id":"l"}}],"center":{"kind":"leaf","slot_id":"c"}}"#).unwrap();
        assert!(
            matches!(sp, LayoutNode::SidePanel { ref sides, .. } if sides[0].weight == 20 && !sides[0].collapsible)
        );
        let tabs =
            decode(r#"{"kind":"tabs","tabs":[{"id":"t1","node":{"kind":"leaf","slot_id":"x"}}]}"#)
                .unwrap();
        assert!(
            matches!(tabs, LayoutNode::Tabs { bar_pos: TabBarPos::Top, active_idx: 0, ref tabs } if tabs[0].label == "t1")
        );
        let vert = decode(r#"{"kind":"split","dir":"vertical","weights":[1],"children":[{"kind":"leaf","slot_id":"x"}]}"#).unwrap();
        assert!(matches!(
            vert,
            LayoutNode::Split {
                dir: SplitDir::Vertical,
                ..
            }
        ));
        let horiz = decode(r#"{"kind":"split","dir":"horizontal","weights":[1],"children":[{"kind":"leaf","slot_id":"x"}]}"#).unwrap();
        assert!(matches!(
            horiz,
            LayoutNode::Split {
                dir: SplitDir::Horizontal,
                ..
            }
        ));

        // Nesting depth >= MAX_DEPTH rejected cleanly:
        // 64 nested SidePanels (1 JSON level per node -> 65 JSON levels, within serde_json's 128 limit)
        // reaches our decode_value depth guard directly with MaxDepthExceeded.
        let mut deep_side_json = r#"{"kind":"leaf","slot_id":"leaf"}"#.to_owned();
        for _ in 0..MAX_DEPTH {
            deep_side_json =
                format!(r#"{{"kind":"side_panel","sides":[],"center":{deep_side_json}}}"#);
        }
        assert_eq!(decode(&deep_side_json), Err(LayoutError::MaxDepthExceeded));

        // 65 nested Splits (130 JSON levels) is also cleanly rejected.
        let mut deep_split_json = r#"{"kind":"leaf","slot_id":"leaf"}"#.to_owned();
        for _ in 0..=MAX_DEPTH {
            deep_split_json = format!(
                r#"{{"kind":"split","dir":"h","weights":[1],"children":[{deep_split_json}]}}"#
            );
        }
        assert!(decode(&deep_split_json).is_err());

        // In-memory depth >= MAX_DEPTH is also bounded in collect_slots / solve / encode.
        let mut deep = LayoutNode::leaf("leaf", "", "", "");
        for _ in 0..MAX_DEPTH {
            deep = LayoutNode::Split {
                dir: SplitDir::Horizontal,
                weights: vec![1],
                children: vec![deep],
            };
        }
        assert_eq!(collect_slots(&deep), [] as [crate::layout::LeafData; 0]);
        assert_eq!(
            solve(&deep, Rect::new(0, 0, 100, 100)),
            [] as [crate::layout::ResolvedSlot; 0]
        );
    }

    #[test]
    fn tier_0_to_3_introspection_gating_wildcard_exclusion_and_redaction() {
        // Subsumption ladder & wildcard sensor exclusion
        assert_eq!(max_granted_tier([]), None);
        assert_eq!(
            max_granted_tier([CAP_LAYOUT_SELF]),
            Some(IntrospectionTier::SelfOnly)
        );
        assert_eq!(
            max_granted_tier([CAP_LAYOUT_INSPECT_PAGE]),
            Some(IntrospectionTier::Page)
        );
        assert_eq!(
            max_granted_tier([CAP_LAYOUT_INSPECT_PAGES]),
            Some(IntrospectionTier::Pages)
        );
        assert_eq!(
            max_granted_tier(["*"]),
            Some(IntrospectionTier::Pages),
            "wildcard `*` must NEVER grant Tier 3 background introspection"
        );
        assert!(!tier_allowed(IntrospectionTier::Background, ["*"]));
        assert!(tier_allowed(IntrospectionTier::Pages, ["*"]));
        assert!(tier_allowed(
            IntrospectionTier::Background,
            [CAP_LAYOUT_INSPECT_BACKGROUND]
        ));
        // Control characters in cap names are rejected
        assert_eq!(max_granted_tier(["layout.inspect.background\n"]), None);

        let sessions = vec![
            SessionDescriptor {
                session_id: "s1".to_owned(),
                app_id: "chess".to_owned(),
                slot_id: Some("left".to_owned()),
                page_id: "work".to_owned(),
                status: SessionStatus::Foreground,
                mode: EmbedMode::Embed,
                rect: Rect::new(0, 0, 50, 40),
                focused: true,
                is_pure: true,
                tick_count: 10,
                last_active_at: 1000,
                escalated: false,
            },
            SessionDescriptor {
                session_id: "s2".to_owned(),
                app_id: "irc".to_owned(),
                slot_id: Some("right".to_owned()),
                page_id: "work".to_owned(),
                status: SessionStatus::Foreground,
                mode: EmbedMode::Embed,
                rect: Rect::new(50, 0, 50, 40),
                focused: false,
                is_pure: false,
                tick_count: 42,
                last_active_at: 2000,
                escalated: true,
            },
            SessionDescriptor {
                session_id: "s3".to_owned(),
                app_id: "notebook".to_owned(),
                slot_id: Some("main".to_owned()),
                page_id: "notes".to_owned(),
                status: SessionStatus::Foreground,
                mode: EmbedMode::Integrate,
                rect: Rect::new(0, 0, 100, 40),
                focused: false,
                is_pure: false,
                tick_count: 7,
                last_active_at: 3000,
                escalated: false,
            },
            SessionDescriptor {
                session_id: "s4".to_owned(),
                app_id: "python-bg".to_owned(),
                slot_id: None,
                page_id: "work".to_owned(),
                status: SessionStatus::Background,
                mode: EmbedMode::Embed,
                rect: Rect::new(0, 0, 0, 0),
                focused: false,
                is_pure: false,
                tick_count: 99,
                last_active_at: 4000,
                escalated: true,
            },
            SessionDescriptor {
                session_id: "s5".to_owned(),
                app_id: "gone".to_owned(),
                slot_id: None,
                page_id: "work".to_owned(),
                status: SessionStatus::Destroyed,
                mode: EmbedMode::Embed,
                rect: Rect::new(0, 0, 0, 0),
                focused: false,
                is_pure: false,
                tick_count: 1,
                last_active_at: 500,
                escalated: true,
            },
        ];

        // Fail-closed when ungranted
        assert_eq!(
            inspect_sessions(IntrospectionTier::SelfOnly, [], "s1", &sessions),
            Err(LayoutError::IntrospectionDenied {
                tier: IntrospectionTier::SelfOnly,
                required_cap: CAP_LAYOUT_SELF,
            })
        );
        assert_eq!(
            inspect_sessions(IntrospectionTier::Background, ["*"], "s1", &sessions),
            Err(LayoutError::IntrospectionDenied {
                tier: IntrospectionTier::Background,
                required_cap: CAP_LAYOUT_INSPECT_BACKGROUND,
            })
        );

        // Tier 0: self only, telemetry redacted even on self!
        let v0 = inspect_sessions(
            IntrospectionTier::SelfOnly,
            [CAP_LAYOUT_SELF],
            "s1",
            &sessions,
        )
        .unwrap();
        let self0 = v0.self_session.as_ref().unwrap();
        assert_eq!(self0.session_id, "s1");
        assert!(self0.tick_count.is_none());
        assert!(self0.last_active_at.is_none());
        assert!(self0.escalated.is_none());
        assert!(v0.slots.is_none() && v0.pages.is_none() && v0.background.is_none());
        let json0 = serde_json::to_string(&v0).unwrap();
        assert!(!json0.contains("tick_count"));
        assert!(!json0.contains("last_active_at"));
        assert!(!json0.contains("escalated"));

        // Tier 1: foreground slots on requester's page only, telemetry redacted
        let v1 = inspect_sessions(
            IntrospectionTier::Page,
            [CAP_LAYOUT_INSPECT_PAGE],
            "s1",
            &sessions,
        )
        .unwrap();
        assert_eq!(v1.page_id.as_deref(), Some("work"));
        let slots1 = v1.slots.as_ref().unwrap();
        assert_eq!(
            slots1
                .iter()
                .map(|s| s.session_id.as_str())
                .collect::<Vec<_>>(),
            vec!["s1", "s2"]
        );
        assert!(
            slots1
                .iter()
                .all(|s| s.tick_count.is_none() && s.escalated.is_none())
        );
        assert!(v1.pages.is_none() && v1.background.is_none());

        // Tier 2: foreground across all pages, background/destroyed hidden, telemetry redacted
        let v2 = inspect_sessions(IntrospectionTier::Pages, ["*"], "s1", &sessions).unwrap();
        let pages2 = v2.pages.as_ref().unwrap();
        assert_eq!(
            pages2.keys().map(String::as_str).collect::<Vec<_>>(),
            vec!["notes", "work"]
        );
        assert_eq!(pages2["notes"].len(), 1);
        assert_eq!(pages2["work"].len(), 2);
        assert!(v2.background.is_none() && v2.escalated.is_none());
        assert!(pages2["work"].iter().all(|s| s.tick_count.is_none()));

        // Tier 3: foreground pages + background/detached + non-destroyed escalated + telemetry
        let v3 = inspect_sessions(
            IntrospectionTier::Background,
            [CAP_LAYOUT_INSPECT_BACKGROUND],
            "s1",
            &sessions,
        )
        .unwrap();
        assert_eq!(v3.self_session.as_ref().unwrap().tick_count, Some(10));
        let bg3 = v3.background.as_ref().unwrap();
        assert_eq!(
            bg3.iter()
                .map(|s| s.session_id.as_str())
                .collect::<Vec<_>>(),
            vec!["s4"]
        );
        assert_eq!(bg3[0].tick_count, Some(99));
        let esc3 = v3.escalated.as_ref().unwrap();
        assert_eq!(
            esc3.iter()
                .map(|s| s.session_id.as_str())
                .collect::<Vec<_>>(),
            vec!["s2", "s4"]
        );
    }
}
