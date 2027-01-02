//! Bevy rendering for validated contract surfaces (design #788 step 2).
//!
//! Two layers, deliberately separated:
//!
//! - A Bevy-independent render model ([`ScreenGrid`]): a validated
//!   [`WorldSurface`] (or the legacy `data` fallback) becomes a grid of
//!   styled cells. This layer is pure, so the contract-parity tests can
//!   prove the native shell presents exactly what the terminal shell
//!   presents, with no window, GPU, or asset server involved.
//! - The Bevy layer ([`ShellRenderPlugin`]): the current view lives in
//!   the [`PresentedView`] resource (the session loop feeds it; tests
//!   and the binary seed it), and a system rebuilds the Bevy UI node
//!   tree — one stable node per grid row, one text span per run of
//!   equally-styled cells — whenever the view's sequence changes. Only
//!   added, removed and visibly changed rows touch the node tree.
//!
//! Colors are the contract's xterm-256 palette indices, mapped to sRGB
//! by [`palette_color`]. Bold runs use an embedded Fira Mono Bold
//! face with the same cell advance as Bevy’s regular monospace face.
//!
//! Every row is drawn at a pinned size ([`CELL_FONT_PX`] in Bevy's
//! built-in monospace face, [`CELL_HEIGHT_PX`] line height), so one
//! terminal cell is exactly [`CELL_WIDTH_PX`] × [`CELL_HEIGHT_PX`]
//! logical pixels. The binary sizes each session's grid from the
//! window with these metrics (#15022), so the host renders for the
//! grid the window can actually show.

use std::collections::BTreeMap;

use accesskit::{Node as SemanticNode, NodeId, Role, Tree, TreeId, TreeUpdate};
use bevy::a11y::AccessibilityNode;
use bevy::asset::{Assets, Handle};
use bevy::prelude::{
    Alpha, App, Children, Color, Commands, Component, Entity, Plugin, PositionType, Query, Res,
    Resource, Startup, Text, TextColor, TextSpan, Update, Val, With, World,
};
use bevy::text::{Font, FontSize, LineHeight, TextFont};
use id::world_presentation::{
    SemanticElement, SemanticNode as SurfaceSemanticNode, SemanticSurface, WorldSurface,
};
use id_render::lower_semantic::{TableCaps, parse_table_caps};

use crate::form::{FormPresenter, FormStatusOutcome, FormWidgets};
use crate::session::SessionView;

/// Export the retained screen rows as a complete, headless AccessKit snapshot.
///
/// Entity IDs are stable for surviving rows in this world only. This is not
/// a platform adapter or an incremental update, and root focus means no
/// observed focused control.
pub fn screen_semantic_snapshot(world: &mut World) -> Option<TreeUpdate> {
    let mut roots =
        world.query_filtered::<(Entity, &AccessibilityNode, Option<&Children>), With<ScreenRoot>>();
    let (entity, root, children) = roots.single(world).ok()?;
    let root_id = NodeId(entity.to_bits());
    let mut root = (**root).clone();
    let rows = children
        .into_iter()
        .flat_map(|children| (&**children).iter().copied())
        .filter(|entity| world.get::<ScreenRow>(*entity).is_some())
        .map(|entity| {
            let node = world.get::<AccessibilityNode>(entity)?;
            Some((NodeId(entity.to_bits()), (**node).clone()))
        })
        .collect::<Option<Vec<_>>>()?;
    root.set_children(rows.iter().map(|(id, _)| *id).collect::<Vec<_>>());
    let mut nodes = Vec::with_capacity(rows.len() + 1);
    nodes.push((root_id, root));
    nodes.extend(rows);
    Some(TreeUpdate {
        nodes,
        tree: Some(Tree::new(root_id)),
        tree_id: TreeId::ROOT,
        focus: root_id,
    })
}


/// Per-world headless incremental projection of retained screen rows.
/// The consumer must apply each returned update in order. A new root gets a
/// complete tree; a surviving root emits only changed or added nodes, with
/// removed rows represented by the root's updated child list. This does not
/// install an OS adapter or claim actual screen-reader focus.
#[derive(Default)]
pub struct ScreenSemanticUpdates {
    root: Option<NodeId>,
    previous: BTreeMap<NodeId, SemanticNode>,
}

impl ScreenSemanticUpdates {
    /// Forget a disconnected tree. The next snapshot is a full tree.
    pub fn reset(&mut self) {
        self.root = None;
        self.previous.clear();
    }

    /// Produce a headless update, or no update for an unchanged frame.
    /// A missing root invalidates the projection; callers must detach their
    /// old consumer before applying a subsequent complete tree.
    pub fn update(&mut self, world: &mut World) -> Option<TreeUpdate> {
        let Some(mut frame) = screen_semantic_snapshot(world) else {
            self.reset();
            return None;
        };
        let root = frame.focus;
        let next: BTreeMap<_, _> = frame.nodes.iter().cloned().collect();
        if self.root == Some(root) {
            frame.tree = None;
            frame.nodes.retain(|(id, node)| self.previous.get(id) != Some(node));
        }
        self.root = Some(root);
        self.previous = next;
        if frame.tree.is_none() && frame.nodes.is_empty() {
            None
        } else {
            Some(frame)
        }
    }
}

/// Font size of every rendered terminal row, in logical pixels.
///
/// This is Bevy's default text size, pinned on the rows so the cell
/// metrics below cannot drift if that default changes.
pub const CELL_FONT_PX: f32 = 20.0;
/// Width of one terminal cell, in logical pixels.
///
/// The rows use Bevy's built-in `FiraMono-subset` face (the
/// `default_font` feature): a monospace font with 1000 units per em
/// and a 600-unit advance on every glyph, so a cell is 0.6 em, which
/// is 12 px at [`CELL_FONT_PX`].
pub const CELL_WIDTH_PX: f32 = 12.0;
/// Height of one terminal row, in logical pixels: the line height
/// pinned on every row (1.2 em, the face's own ascent plus descent).
pub const CELL_HEIGHT_PX: f32 = 24.0;

/// The pinned text font for terminal rows and their spans.
fn cell_font() -> TextFont {
    TextFont {
        font_size: FontSize::Px(CELL_FONT_PX),
        ..Default::default()
    }
}

/// One styled cell of the render model.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderCell {
    /// Glyph(s) for this cell; empty for a wide glyph's continuation.
    pub symbol: String,
    /// Foreground color (xterm-256 palette index from the surface).
    pub fg: Color,
    /// Background color (xterm-256 palette index from the surface).
    pub bg: Color,
    /// Bold flag from the surface cell.
    pub bold: bool,
    /// Italic flag from the surface cell (SGR 3).
    pub italic: bool,
    /// Strikethrough flag from the surface cell (SGR 9).
    pub strike: bool,
    /// Dim / faint flag from the surface cell (SGR 2).
    pub dim: bool,
    /// Optional foreground opacity percentage (`0..=100`).
    pub opacity: Option<u8>,
    /// Terminal columns this cell occupies (2 for a wide glyph).
    pub columns: u8,
}

impl RenderCell {
    /// An unstyled cell carrying one symbol (fallback / text surfaces).
    fn plain(symbol: &str) -> Self {
        Self {
            symbol: symbol.to_owned(),
            fg: Color::WHITE,
            bg: Color::BLACK,
            bold: false,
            italic: false,
            strike: false,
            dim: false,
            opacity: None,
            columns: 1,
        }
    }

    /// Foreground color adjusted for `dim` and `opacity` percentage.
    #[must_use]
    pub fn effective_fg(&self) -> Color {
        let mut alpha = self.opacity.map_or(1.0_f32, |pct| f32::from(pct.min(100)) / 100.0);
        if self.dim {
            alpha *= 0.65;
        }
        self.fg.with_alpha(alpha.clamp(0.0, 1.0))
    }
}

/// Style flags carried onto spawned Bevy [`TextSpan`] entities so headless
/// tests and renderers can inspect every cell attribute (`bold`, `italic`,
/// `strike`, `dim`, `opacity`).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellStyleFlags {
    /// Bold attribute.
    pub bold: bool,
    /// Italic attribute.
    pub italic: bool,
    /// Strikethrough attribute.
    pub strike: bool,
    /// Dim / faint attribute.
    pub dim: bool,
    /// Optional foreground opacity percentage (`0..=100`).
    pub opacity: Option<u8>,
}

/// One coalesced run of cells sharing identical visual styling.
#[derive(Clone, Debug, PartialEq)]
pub struct StyledRowRun {
    /// Concatenated text of the run.
    pub text: String,
    /// Effective foreground color (with `dim` and `opacity` applied).
    pub fg: Color,
    /// Background color.
    pub bg: Color,
    /// Style flags for this run.
    pub style: CellStyleFlags,
}

/// Interactive state for a `semantic/1` `<table>` element, honoring
/// [`parse_table_caps`] (`sortable`, `filterable`, `searchable`, `default_sort`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticTableState {
    /// Header column labels extracted from header rows.
    pub headers: Vec<String>,
    /// Unfiltered, unsorted data rows in document order.
    pub rows: Vec<Vec<String>>,
    /// Declared table capabilities parsed via `id_render::lower_semantic::parse_table_caps`.
    pub caps: TableCaps,
    /// Active sort column index, if sorting is active.
    pub sort_column: Option<usize>,
    /// Sort direction (`true` = ascending, `false` = descending).
    pub sort_ascending: bool,
    /// Per-column substring filters (active only when `caps.filterable`).
    pub column_filters: BTreeMap<usize, String>,
    /// Global substring search query (active only when `caps.searchable`).
    pub search_query: Option<String>,
}

fn semantic_node_text(node: &SurfaceSemanticNode) -> String {
    match node {
        SurfaceSemanticNode::TextFragment(text) => text.clone(),
        SurfaceSemanticNode::Element(el) => {
            let mut out = String::new();
            if let Some(text) = &el.text {
                out.push_str(text);
            }
            for child in &el.children {
                let piece = semantic_node_text(child);
                if !piece.is_empty() {
                    if !out.is_empty() && !out.ends_with(' ') {
                        out.push(' ');
                    }
                    out.push_str(&piece);
                }
            }
            out
        }
    }
}

fn semantic_attrs_as_strings(attrs: &BTreeMap<String, serde_json::Value>) -> BTreeMap<String, String> {
    attrs
        .iter()
        .filter_map(|(k, v)| match v {
            serde_json::Value::String(s) => Some((k.clone(), s.clone())),
            serde_json::Value::Bool(b) => Some((k.clone(), b.to_string())),
            serde_json::Value::Number(n) => Some((k.clone(), n.to_string())),
            _ => None,
        })
        .collect()
}

fn parse_default_sort_spec(spec: &str, headers: &[String]) -> Option<(usize, bool)> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (col_spec, dir_spec) = match trimmed.split_once(':') {
        Some((c, d)) => (c.trim(), d.trim().to_ascii_lowercase()),
        None => (trimmed, "asc".to_owned()),
    };
    let ascending = dir_spec != "desc";
    if let Ok(index) = col_spec.parse::<usize>() {
        return Some((index, ascending));
    }
    headers
        .iter()
        .position(|h| h.eq_ignore_ascii_case(col_spec))
        .map(|idx| (idx, ascending))
}

impl SemanticTableState {
    /// Build a [`SemanticTableState`] from a `semantic/1` `"table"` element,
    /// parsing its capability attributes via [`parse_table_caps`].
    #[must_use]
    pub fn from_semantic_element(element: &SemanticElement) -> Option<Self> {
        if element.kind != "table" {
            return None;
        }
        let str_attrs = semantic_attrs_as_strings(&element.attrs);
        let caps = parse_table_caps(&str_attrs);
        let mut headers = Vec::new();
        let mut rows = Vec::new();
        for child in &element.children {
            let SurfaceSemanticNode::Element(row_el) = child else {
                continue;
            };
            if row_el.kind != "row" {
                continue;
            }
            let mut is_header = false;
            let mut cells = Vec::new();
            for cell_node in &row_el.children {
                if let SurfaceSemanticNode::Element(cell_el) = cell_node
                    && cell_el.kind == "cell"
                {
                    if cell_el
                        .attrs
                        .get("kind")
                        .and_then(serde_json::Value::as_str)
                        == Some("header")
                    {
                        is_header = true;
                    }
                    cells.push(semantic_node_text(cell_node).trim().to_owned());
                }
            }
            if is_header && headers.is_empty() {
                headers = cells;
            } else if !cells.is_empty() {
                rows.push(cells);
            }
        }
        let (sort_column, sort_ascending) = caps
            .default_sort
            .as_deref()
            .and_then(|spec| parse_default_sort_spec(spec, &headers))
            .map_or((None, true), |(col, asc)| (Some(col), asc));
        Some(Self {
            headers,
            rows,
            caps,
            sort_column,
            sort_ascending,
            column_filters: BTreeMap::new(),
            search_query: None,
        })
    }

    /// Sort by zero-based column index `col` when `caps.sortable` is enabled.
    /// Returns `false` if the table is not sortable or `col` is out of bounds.
    pub fn sort_by_column(&mut self, col: usize, ascending: bool) -> bool {
        if !self.caps.sortable {
            return false;
        }
        let col_count = self
            .headers
            .len()
            .max(self.rows.iter().map(Vec::len).max().unwrap_or(0));
        if col >= col_count {
            return false;
        }
        self.sort_column = Some(col);
        self.sort_ascending = ascending;
        true
    }

    /// Set or clear a per-column substring filter when `caps.filterable` is enabled.
    /// Returns `false` if the table is not filterable.
    pub fn set_filter(&mut self, col: usize, needle: Option<String>) -> bool {
        if !self.caps.filterable {
            return false;
        }
        match needle.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) {
            Some(value) => {
                self.column_filters.insert(col, value);
            }
            None => {
                self.column_filters.remove(&col);
            }
        }
        true
    }

    /// Set or clear the global substring search query when `caps.searchable` is enabled.
    /// Returns `false` if the table is not searchable.
    pub fn set_search(&mut self, query: Option<String>) -> bool {
        if !self.caps.searchable {
            return false;
        }
        self.search_query = query.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
        true
    }

    /// Compute the currently visible rows after applying column filters,
    /// global search, and sorting.
    #[must_use]
    pub fn visible_rows(&self) -> Vec<&[String]> {
        let search_lower = self.search_query.as_deref().map(str::to_lowercase);
        let mut out: Vec<&[String]> = self
            .rows
            .iter()
            .filter(|row| {
                for (col, needle) in &self.column_filters {
                    let cell = row.get(*col).map_or("", String::as_str);
                    if !cell.to_lowercase().contains(&needle.to_lowercase()) {
                        return false;
                    }
                }
                if let Some(q) = &search_lower
                    && !row
                        .iter()
                        .any(|cell| cell.to_lowercase().contains(q.as_str()))
                {
                    return false;
                }
                true
            })
            .map(Vec::as_slice)
            .collect();

        if let Some(col) = self.sort_column {
            out.sort_by(|a, b| {
                let left = a.get(col).map_or("", String::as_str);
                let right = b.get(col).map_or("", String::as_str);
                let ord = compare_table_cells(left, right);
                if self.sort_ascending {
                    ord
                } else {
                    ord.reverse()
                }
            });
        }
        out
    }

    /// Render the table to deterministic aligned lines for native display.
    #[must_use]
    pub fn render_lines(&self) -> Vec<String> {
        let visible = self.visible_rows();
        let col_count = self
            .headers
            .len()
            .max(visible.iter().map(|r| r.len()).max().unwrap_or(0));
        if col_count == 0 {
            return Vec::new();
        }
        let mut widths = vec![0usize; col_count];
        for (idx, header) in self.headers.iter().enumerate() {
            widths[idx] = widths[idx].max(header.chars().count());
        }
        for row in &visible {
            for (idx, cell) in row.iter().enumerate() {
                widths[idx] = widths[idx].max(cell.chars().count());
            }
        }
        let format_row = |cells: &[String]| -> String {
            (0..col_count)
                .map(|i| {
                    let val = cells.get(i).map_or("", String::as_str);
                    format!("{val:<width$}", width = widths[i])
                })
                .collect::<Vec<_>>()
                .join(" | ")
        };
        let mut lines = Vec::new();
        if !self.headers.is_empty() {
            lines.push(format_row(&self.headers));
            let sep = widths
                .iter()
                .map(|w| "-".repeat((*w).max(1)))
                .collect::<Vec<_>>()
                .join("-+-");
            lines.push(sep);
        }
        for row in &visible {
            lines.push(format_row(row));
        }
        if self.caps.any() {
            lines.push(format!("[table: {}]", self.caps.caps_list()));
        }
        lines
    }
}

fn render_semantic_node_lines(node: &SurfaceSemanticNode, lines: &mut Vec<String>) {
    match node {
        SurfaceSemanticNode::TextFragment(text) => {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                lines.push(trimmed.to_owned());
            }
        }
        SurfaceSemanticNode::Element(el) => match el.kind.as_str() {
            "table" => {
                if let Some(table) = SemanticTableState::from_semantic_element(el) {
                    lines.extend(table.render_lines());
                }
            }
            "heading" => {
                let text = semantic_node_text(node);
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    lines.push(format!("# {trimmed}"));
                }
            }
            "button" => {
                let label = semantic_node_text(node);
                let trimmed = label.trim();
                if !trimmed.is_empty() {
                    lines.push(format!("[{trimmed}]"));
                }
            }
            "divider" => {
                lines.push("---".to_owned());
            }
            _ => {
                if let Some(text) = &el.text {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        lines.push(trimmed.to_owned());
                    }
                }
                for child in &el.children {
                    render_semantic_node_lines(child, lines);
                }
            }
        },
    }
}

/// Render a validated [`SemanticSurface`] into lines using [`SemanticTableState`]
/// for tables and preserving top-level actions.
#[must_use]
pub fn render_semantic_surface_lines(semantic: &SemanticSurface) -> Vec<String> {
    let mut lines = Vec::new();
    if !semantic.title.trim().is_empty() {
        lines.push(semantic.title.trim().to_owned());
    }
    render_semantic_node_lines(&semantic.root, &mut lines);
    if !semantic.actions.is_empty() {
        let bar = semantic
            .actions
            .iter()
            .map(|a| format!("[{}]", a.label))
            .collect::<Vec<_>>()
            .join(" ");
        lines.push(bar);
    }
    lines
}

/// A whole view as a grid of styled cells, ready for a presenter.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenGrid {
    /// Width in terminal columns.
    pub width: u16,
    /// Height in terminal rows.
    pub height: u16,
    /// Row-major rows of cells; each row's cells sum to `width` columns
    /// for a `Screen` surface, and are single unstyled runs otherwise.
    pub rows: Vec<Vec<RenderCell>>,
}

impl ScreenGrid {
    /// Render model for a validated surface.
    #[must_use]
    pub fn from_surface(surface: &WorldSurface) -> Self {
        match surface {
            WorldSurface::Screen(screen) => {
                let width = screen.width;
                let height = screen.height;
                let mut rows = Vec::with_capacity(usize::from(height));
                for row in screen.cells.chunks(usize::from(width.max(1))) {
                    rows.push(
                        row.iter()
                            .map(|cell| RenderCell {
                                symbol: cell.symbol.clone(),
                                fg: palette_color(cell.fg),
                                bg: palette_color(cell.bg),
                                bold: cell.bold,
                                italic: cell.italic,
                                strike: cell.strike,
                                dim: cell.dim,
                                opacity: cell.opacity,
                                columns: cell.columns,
                            })
                            .collect(),
                    );
                }
                Self {
                    width,
                    height,
                    rows,
                }
            }
            WorldSurface::Semantic(semantic) => {
                let lines = render_semantic_surface_lines(semantic);
                if lines.is_empty() {
                    Self::from_text(&semantic.text_projection())
                } else {
                    Self::from_text(&lines.join("\n"))
                }
            }
            // Text and Form surfaces have no per-cell styling in the
            // contract; present their deterministic text projection as
            // unstyled lines, exactly as the terminal shell does.
            other => Self::from_text(&other.text_projection()),
        }
    }

    /// Render model for plain text (the legacy `data` fallback).
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        let rows: Vec<Vec<RenderCell>> = text
            .lines()
            .map(|line| {
                if line.is_empty() {
                    Vec::new()
                } else {
                    vec![RenderCell::plain(line)]
                }
            })
            .collect();
        let width = rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|cell| cell.symbol.chars().count())
                    .sum::<usize>()
            })
            .max()
            .unwrap_or(0);
        Self {
            width: u16::try_from(width).unwrap_or(u16::MAX),
            height: u16::try_from(rows.len()).unwrap_or(u16::MAX),
            rows,
        }
    }

    /// Render model for one session view: the validated surface when
    /// the host supplied one, the legacy `data` text otherwise. This is
    /// the same fallback rule as [`crate::present`], lifted to the
    /// styled grid.
    #[must_use]
    pub fn from_view(view: &SessionView) -> Self {
        view.surface
            .as_ref()
            .map_or_else(|| Self::from_text(&view.data), Self::from_surface)
    }

    /// The grid's text projection — must equal the surface's own
    /// `text_projection()` for a `Screen` surface (parity oracle).
    #[must_use]
    pub fn text_projection(&self) -> String {
        self.rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|cell| cell.symbol.as_str())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Consecutive cells sharing one style, as (text, fg, bg, bold)
    /// runs — preserved for parity tests.
    #[must_use]
    pub fn row_runs(row: &[RenderCell]) -> Vec<(String, Color, Color, bool)> {
        let mut runs: Vec<(String, Color, Color, bool)> = Vec::new();
        for cell in row {
            match runs.last_mut() {
                Some((text, fg, bg, bold))
                    if *fg == cell.fg && *bg == cell.bg && *bold == cell.bold =>
                {
                    text.push_str(&cell.symbol);
                }
                _ => runs.push((cell.symbol.clone(), cell.fg, cell.bg, cell.bold)),
            }
        }
        runs
    }

    /// Consecutive cells sharing full style attributes (`fg`, `bg`, `bold`,
    /// `italic`, `strike`, `dim`, `opacity`) — used by the Bevy UI renderer.
    #[must_use]
    pub fn styled_row_runs(row: &[RenderCell]) -> Vec<StyledRowRun> {
        let mut runs: Vec<StyledRowRun> = Vec::new();
        for cell in row {
            let style = CellStyleFlags {
                bold: cell.bold,
                italic: cell.italic,
                strike: cell.strike,
                dim: cell.dim,
                opacity: cell.opacity,
            };
            let fg = cell.effective_fg();
            match runs.last_mut() {
                Some(last) if last.fg == fg && last.bg == cell.bg && last.style == style => {
                    last.text.push_str(&cell.symbol);
                }
                _ => runs.push(StyledRowRun {
                    text: cell.symbol.clone(),
                    fg,
                    bg: cell.bg,
                    style,
                }),
            }
        }
        runs
    }

    /// Return `true` when the grid contains no rows.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Number of rendered rows in this grid.
    #[must_use]
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// Total number of styled cells across all rows.
    #[must_use]
    pub fn cell_count(&self) -> usize {
        self.rows.iter().map(Vec::len).sum()
    }

    /// Borrow the styled cells for a single row by zero-based index.
    #[must_use]
    pub fn row(&self, index: usize) -> Option<&[RenderCell]> {
        self.rows.get(index).map(Vec::as_slice)
    }

    /// Return `true` if any cell in the grid carries the bold attribute.
    #[must_use]
    pub fn has_bold_cells(&self) -> bool {
        self.rows.iter().flatten().any(|cell| cell.bold)
    }
}

/// Map an xterm-256 palette index to its sRGB color.
///
/// Indices 0–15 are the standard/bright system colors, 16–231 the
/// 6×6×6 color cube, and 232–255 the grayscale ramp.
#[must_use]
pub fn palette_color(index: u8) -> Color {
    const SYSTEM: [[u8; 3]; 16] = [
        [0, 0, 0],
        [128, 0, 0],
        [0, 128, 0],
        [128, 128, 0],
        [0, 0, 128],
        [128, 0, 128],
        [0, 128, 128],
        [192, 192, 192],
        [128, 128, 128],
        [255, 0, 0],
        [0, 255, 0],
        [255, 255, 0],
        [0, 0, 255],
        [255, 0, 255],
        [0, 255, 255],
        [255, 255, 255],
    ];
    let [r, g, b] = match index {
        0..=15 => SYSTEM[usize::from(index)],
        16..=231 => {
            let n = index - 16;
            let levels = [0_u8, 95, 135, 175, 215, 255];
            [
                levels[usize::from(n / 36)],
                levels[usize::from((n % 36) / 6)],
                levels[usize::from(n % 6)],
            ]
        }
        232..=255 => {
            let v = 8 + (index - 232) * 10;
            [v, v, v]
        }
    };
    Color::srgb(
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
    )
}

/// The view the renderer currently presents. The session loop replaces
/// this as host `view` frames arrive; `None` renders nothing.
#[derive(Resource, Clone, Debug, Default)]
pub struct PresentedView(pub Option<SessionView>);

impl PresentedView {
    /// Return `true` when a host view is currently mounted.
    #[must_use]
    pub fn is_present(&self) -> bool {
        self.0.is_some()
    }

    /// Sequence number of the currently presented view, if any.
    #[must_use]
    pub fn sequence(&self) -> Option<u64> {
        self.0.as_ref().map(|view| view.sequence)
    }
}

/// The trusted form currently rendered (#8938), or `None`.
///
/// The session loop feeds every new view through
/// [`FormPresenter::present`] and every `form_result_status` reply
/// through [`FormPresenter::settle`], so the native shell rotates the
/// presentation token exactly as the SSH presenter does.
#[derive(Resource, Clone, Debug, Default)]
pub struct PresentedForm(pub FormPresenter);

impl PresentedForm {
    /// Fold one presented surface: a trusted form renders widgets, any
    /// other view clears them.
    pub fn apply_view(&mut self, view: &SessionView) {
        self.0.present(view.surface.as_ref());
    }

    /// Fold one `form_result_status` reply; returns the widgets to draw
    /// when the form was re-presented with a rotated token.
    pub fn apply_status(&mut self, status: &serde_json::Value) -> Option<FormWidgets> {
        match self.0.settle(status) {
            Some(FormStatusOutcome::RePresented(_)) => self.0.widgets(),
            _ => None,
        }
    }

    /// Return `true` when a trusted form is actively mounted.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.0.active().is_some()
    }
}

/// Flat, render-ready lines for a trusted form: title, one line per
/// field, one line per action. Widget rows come from this client's own
/// manifest (see [`crate::form`]); nothing here is guest markup.
#[must_use]
pub fn form_widget_lines(widgets: &FormWidgets) -> Vec<String> {
    let mut lines = vec![widgets.title.clone()];
    for row in &widgets.rows {
        lines.push(format!("{} [{}]", row.caption, row.hint));
    }
    for action in &widgets.actions {
        lines.push(format!(
            "[{}]{}",
            action.id,
            if action.cancel { " (cancel)" } else { "" }
        ));
    }
    lines
}

/// Marker for the root UI node the renderer owns.
#[derive(Component)]
struct ScreenRoot;

/// Marker for one rendered row node (its grid row index).
#[derive(Component)]
struct ScreenRow {
    index: usize,
    cells: Vec<RenderCell>,
}

/// Shared asset handle for styled runs. Embedding the font lets the
/// release binary present bold without a system font or assets folder.
#[derive(Debug, Resource)]
struct BoldCellFont(Handle<Font>);

const BOLD_FONT_BYTES: &[u8] = include_bytes!("../assets/FiraMono-Bold.ttf");

/// Bevy plugin: presents [`PresentedView`] as a UI node tree.
///
/// Register after Bevy's UI/text plugins (the binary uses
/// `DefaultPlugins`). The rebuild system itself only spawns plain
/// `Node`/`Text`/`TextSpan` components, so tests can run it under
/// `MinimalPlugins` and inspect the spawned tree headlessly.
#[derive(Debug)]
pub struct ShellRenderPlugin;

impl Plugin for ShellRenderPlugin {
    fn build(&self, app: &mut App) {
        // The live app already has this resource through TextPlugin.
        // Register it here too so the headless model exercises real handles.
        app.init_resource::<Assets<Font>>();
        let bold_handle = app
            .world_mut()
            .resource_mut::<Assets<Font>>()
            .add(Font::from_bytes(BOLD_FONT_BYTES.to_vec()));
        app.insert_resource(BoldCellFont(bold_handle))
            .init_resource::<PresentedView>()
            .init_resource::<PresentedForm>()
            .add_systems(Startup, spawn_root)
            .add_systems(Update, rebuild_rows);
    }
}

pub(crate) fn screen_root_node(directory_layout: bool) -> bevy::prelude::Node {
    let (left, width) = if directory_layout {
        (
            Val::Percent(crate::directory::DIRECTORY_PANEL_PERCENT),
            Val::Percent(100.0 - crate::directory::DIRECTORY_PANEL_PERCENT),
        )
    } else {
        (Val::Percent(0.0), Val::Percent(100.0))
    };
    bevy::prelude::Node {
        position_type: PositionType::Absolute,
        left,
        top: Val::Percent(0.0),
        flex_direction: bevy::prelude::FlexDirection::Column,
        width,
        height: Val::Percent(100.0),
        overflow: bevy::prelude::Overflow::clip(),
        ..Default::default()
    }
}

fn spawn_root(
    mut commands: Commands<'_, '_>,
    directory_layout: Option<Res<'_, crate::directory::DirectoryPanelLayout>>,
) {
    // Bevy's window adapter follows the child entity order of a
    // semantic parent, so screen rows are read in visual order.
    let mut semantics = SemanticNode::new(Role::Group);
    semantics.set_label("World view");
    commands.spawn((
        ScreenRoot,
        screen_root_node(directory_layout.is_some()),
        AccessibilityNode::from(semantics),
    ));
}

/// Reconcile the displayed rows when the view sequence or form changes.
#[allow(clippy::needless_pass_by_value)]
fn rebuild_rows(
    presented: Res<'_, PresentedView>,
    form: Res<'_, PresentedForm>,
    bold_font: Res<'_, BoldCellFont>,
    mut last_sequence: bevy::prelude::Local<'_, Option<u64>>,
    mut last_form: bevy::prelude::Local<'_, Option<String>>,
    roots: Query<'_, '_, Entity, With<ScreenRoot>>,
    rows: Query<'_, '_, (Entity, &ScreenRow, Option<&Children>, &AccessibilityNode)>,
    mut commands: Commands<'_, '_>,
) {
    let sequence = presented.0.as_ref().map(|view| view.sequence);
    let form_id = form.0.active().map(|active| active.form_id.clone());
    if sequence == *last_sequence && form_id == *last_form {
        return;
    }
    let form_changed = form_id != *last_form;
    *last_sequence = sequence;
    *last_form = form_id;

    let (Ok(root), Some(view)) = (roots.single(), presented.0.as_ref()) else {
        for (entity, _, _, _) in &rows {
            commands.entity(entity).despawn();
        }
        return;
    };
    let mut previous = BTreeMap::new();
    for (entity, row, children, semantics) in &rows {
        // A different form is a new semantic surface, not the same
        // numbered rows with different text.
        if form_changed {
            commands.entity(entity).despawn();
        } else {
            previous.insert(row.index, (entity, row, children, semantics));
        }
    }
    // #8938: a trusted form renders its widgets; anything else renders
    // the view as before (a form surface without trust falls through to
    // its escape-free text projection inside ScreenGrid).
    let grid = match (form.0.active(), form.0.widgets()) {
        (Some(_), Some(widgets)) => ScreenGrid::from_text(&form_widget_lines(&widgets).join("\n")),
        _ => ScreenGrid::from_view(view),
    };
    for (index, row) in grid.rows.into_iter().enumerate() {
        let label = row
            .iter()
            .map(|cell| cell.symbol.as_str())
            .collect::<String>();
        let label = label.trim_end();
        let (entity, semantics_changed) = match previous.remove(&index) {
            Some((_, old, _, _)) if old.cells == row => continue,
            Some((entity, _, children, semantics)) => {
                if let Some(children) = children {
                    for child in &**children {
                        commands.entity(*child).despawn();
                    }
                }
                (entity, semantics.value() != Some(label))
            }
            None => {
                let entity = commands
                    .spawn((
                        bevy::prelude::Node::default(),
                        Text::new(""),
                        cell_font(),
                        LineHeight::Px(CELL_HEIGHT_PX),
                    ))
                    .id();
                commands.entity(root).add_child(entity);
                (entity, true)
            }
        };
        if semantics_changed {
            let mut semantics = SemanticNode::new(Role::Label);
            semantics.set_value(label.to_owned());
            commands
                .entity(entity)
                .insert(AccessibilityNode::from(semantics));
        }
        commands.entity(entity).with_children(|parent| {
            for run in ScreenGrid::styled_row_runs(&row) {
                let font = if run.style.bold {
                    cell_font().with_font(bold_font.0.clone())
                } else {
                    cell_font()
                };
                parent.spawn((
                    TextSpan::new(run.text),
                    TextColor(run.fg),
                    font,
                    LineHeight::Px(CELL_HEIGHT_PX),
                    run.style,
                ));
            }
        });
        commands
            .entity(entity)
            .insert(ScreenRow { index, cells: row });
    }
    for (entity, _, _, _) in previous.into_values() {
        commands.entity(entity).despawn();
    }
}

/// Build a headless app with only the render plugin (tests, tools).
#[must_use]
pub fn headless_app() -> App {
    let mut app = App::new();
    app.add_plugins(bevy::prelude::MinimalPlugins)
        .add_plugins(ShellRenderPlugin);
    app
}

/// Present `view` in `world` and run one update (headless helper).
pub fn present_in_world(world: &mut World, view: SessionView) {
    world.resource_mut::<PresentedView>().0 = Some(view);
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use id::world_presentation::parse_surface;

    #[test]
    fn default_plugins_render_ui_images_and_text() {
        use bevy::app::PluginGroup;
        use bevy::prelude::DefaultPlugins;
        use bevy::ui_render::UiRenderPlugin;

        // A layout-only UI still builds its nodes without presenting pixels.
        assert!(DefaultPlugins.build().enabled::<UiRenderPlugin>());
    }

    fn screen_view() -> SessionView {
        let mut state = crate::session::SessionState::default();
        state
            .apply_server_frame(serde_json::json!({
                "type": "view", "sequence": 7, "data": "fallback",
                "surface": {"kind": "screen", "version": 1, "width": 2, "height": 1, "cells": [
                    {"symbol": "h", "fg": 9, "bg": 0, "bold": true, "columns": 1},
                    {"symbol": "i", "fg": 9, "bg": 0, "bold": true, "columns": 1}
                ]},
                "view_revision": 0
            }))
            .unwrap();
        state.view().unwrap().clone()
    }

    #[test]
    fn palette_matches_xterm_256_layout() {
        assert_eq!(palette_color(0), Color::srgb(0.0, 0.0, 0.0));
        assert_eq!(palette_color(15), Color::srgb(1.0, 1.0, 1.0));
        // Cube: index 196 = bright red corner (255, 0, 0).
        assert_eq!(palette_color(196), Color::srgb(1.0, 0.0, 0.0));
        // Grayscale: index 232 starts at 8, index 255 is 238.
        assert_eq!(
            palette_color(255),
            Color::srgb(238.0 / 255.0, 238.0 / 255.0, 238.0 / 255.0)
        );
    }

    #[test]
    fn screen_grid_preserves_styles_and_matches_text_projection() {
        let view = screen_view();
        let grid = ScreenGrid::from_view(&view);
        assert_eq!(grid.width, 2);
        assert_eq!(grid.height, 1);
        assert_eq!(grid.text_projection(), "hi");
        let runs = ScreenGrid::row_runs(&grid.rows[0]);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].0, "hi");
        assert!(runs[0].3, "bold flag must survive into the run");
    }

    #[test]
    fn text_surface_and_fallback_render_as_unstyled_lines() {
        let surface = parse_surface(r#"{"kind":"text","version":1,"lines":["one","two"]}"#)
            .unwrap()
            .expect("text surface");
        let grid = ScreenGrid::from_surface(&surface);
        assert_eq!(grid.text_projection(), "one\ntwo");

        let fallback = ScreenGrid::from_text("legacy\ntext");
        assert_eq!(fallback.text_projection(), "legacy\ntext");
        assert_eq!(fallback.height, 2);
    }

    #[test]
    fn renderer_spawns_one_row_with_the_view_text() {
        let mut app = headless_app();
        app.update(); // startup: root
        present_in_world(app.world_mut(), screen_view());
        app.update(); // rebuild rows

        let mut query = app.world_mut().query::<(&TextSpan, &TextColor)>();
        let spans: Vec<String> = query
            .iter(app.world())
            .map(|(span, _)| span.0.clone())
            .collect();
        assert_eq!(spans, vec!["hi".to_string()]);
    }

    #[test]
    #[allow(clippy::panic)]
    fn only_bold_runs_use_the_embedded_monospace_face() {
        use bevy::text::FontSource;

        let mut app = headless_app();
        app.update();
        let mut state = crate::session::SessionState::default();
        state
            .apply_server_frame(serde_json::json!({
                "type": "view", "sequence": 8, "data": "fallback",
                "surface": {"kind": "screen", "version": 1, "width": 2, "height": 1, "cells": [
                    {"symbol": "a", "fg": 9, "bg": 0, "bold": false, "columns": 1},
                    {"symbol": "b", "fg": 9, "bg": 0, "bold": true, "columns": 1}
                ]},
                "view_revision": 0
            }))
            .unwrap();
        present_in_world(app.world_mut(), state.view().unwrap().clone());
        app.update();

        let bold = app.world().resource::<BoldCellFont>().0.id();
        let regular = match cell_font().font {
            FontSource::Handle(handle) => handle.id(),
            _ => panic!("expected the default monospace handle"),
        };
        assert_ne!(regular, bold);
        assert!(app.world().resource::<Assets<Font>>().get(bold).is_some());

        let mut query = app
            .world_mut()
            .query::<(&TextSpan, &TextFont, &LineHeight)>();
        let mut spans = query
            .iter(app.world())
            .map(|(span, font, height)| {
                let FontSource::Handle(handle) = &font.font else {
                    panic!("expected a static font handle");
                };
                assert_eq!(font.font_size, FontSize::Px(CELL_FONT_PX));
                assert_eq!(*height, LineHeight::Px(CELL_HEIGHT_PX));
                (span.0.as_str(), handle.id())
            })
            .collect::<Vec<_>>();
        spans.sort_unstable_by_key(|(text, _)| *text);
        assert_eq!(spans, vec![("a", regular), ("b", bold)]);
    }

    #[test]
    fn rows_and_spans_carry_the_pinned_cell_metrics() {
        let mut app = headless_app();
        app.update();
        present_in_world(app.world_mut(), screen_view());
        app.update();

        // Oracle: #15022 sizes the session grid from CELL_WIDTH_PX x
        // CELL_HEIGHT_PX, so every row and span must be drawn at
        // exactly that font size and line height, not Bevy's
        // defaults (which could change underneath the shell).
        let mut rows = app
            .world_mut()
            .query_filtered::<(&TextFont, &LineHeight), With<ScreenRow>>();
        let rows: Vec<(FontSize, LineHeight)> = rows
            .iter(app.world())
            .map(|(font, line)| (font.font_size, *line))
            .collect();
        assert_eq!(rows.len(), 1);
        let mut spans = app
            .world_mut()
            .query_filtered::<(&TextFont, &LineHeight), With<TextSpan>>();
        let spans: Vec<(FontSize, LineHeight)> = spans
            .iter(app.world())
            .map(|(font, line)| (font.font_size, *line))
            .collect();
        assert_eq!(spans.len(), 1);
        for (font_size, line_height) in rows.into_iter().chain(spans) {
            assert!(
                matches!(font_size, FontSize::Px(px) if (px - CELL_FONT_PX).abs() < f32::EPSILON),
                "{font_size:?}"
            );
            assert_eq!(line_height, LineHeight::Px(CELL_HEIGHT_PX));
        }
        // The metrics are the face's: 0.6 em wide, 1.2 em tall.
        assert!((CELL_WIDTH_PX - CELL_FONT_PX * 0.6).abs() < f32::EPSILON);
        assert!((CELL_HEIGHT_PX - CELL_FONT_PX * 1.2).abs() < 1e-4);
    }

    #[test]
    fn row_identity_survives_updates_and_unchanged_spans_are_not_recreated() {
        fn rows(world: &mut World) -> Vec<(usize, Entity, Vec<Entity>)> {
            let mut query = world.query::<(Entity, &ScreenRow, Option<&Children>)>();
            let mut rows = query
                .iter(world)
                .map(|(entity, row, children)| {
                    (
                        row.index,
                        entity,
                        children.map_or_else(Vec::new, |ids| ids.to_vec()),
                    )
                })
                .collect::<Vec<_>>();
            rows.sort_unstable_by_key(|(index, ..)| *index);
            rows
        }

        let mut app = headless_app();
        let mut present = |sequence, data: &str| {
            present_in_world(
                app.world_mut(),
                SessionView {
                    sequence,
                    data: data.to_owned(),
                    surface: None,
                },
            );
            app.update();
            rows(app.world_mut())
        };
        let first = present(1, "one\ntwo");
        let changed = present(2, "one\nchanged\nthree");
        assert_eq!(first.len(), 2);
        assert_eq!(changed.len(), 3);
        assert_eq!(changed[0], first[0], "untouched row and spans are stable");
        assert_eq!(changed[1].1, first[1].1, "updated row retains its ID");
        assert_ne!(changed[1].2, first[1].2, "updated content gets new spans");
        let shortened = present(3, "one");
        assert_eq!(shortened, vec![first[0].clone()]);
        let returned = present(4, "one\ntwo");
        assert_eq!(returned[0], first[0]);
        assert_ne!(
            returned[1].1, changed[1].1,
            "removed row is not resurrected"
        );
    }

    #[test]
    fn accessibility_rows_keep_order_and_exact_text_without_style_duplicates() {
        fn view(sequence: u64, data: &str) -> SessionView {
            SessionView {
                sequence,
                data: data.to_owned(),
                surface: None,
            }
        }

        fn semantics(world: &mut World) -> Vec<(Entity, String)> {
            let mut roots =
                world.query_filtered::<(&AccessibilityNode, &Children), With<ScreenRoot>>();
            let (root, children) = roots.single(world).unwrap();
            assert_eq!(root.role(), Role::Group);
            assert_eq!(root.label(), Some("World view"));
            (&**children)
                .iter()
                .map(|entity| {
                    let node = world.get::<AccessibilityNode>(*entity).unwrap();
                    assert_eq!(node.role(), Role::Label);
                    (*entity, node.value().unwrap_or_default().to_owned())
                })
                .collect()
        }

        let mut app = headless_app();
        present_in_world(app.world_mut(), view(1, "alpha beta  \nsecond"));
        app.update();
        let original = semantics(app.world_mut());
        assert_eq!(
            original
                .iter()
                .map(|row| row.1.as_str())
                .collect::<Vec<_>>(),
            ["alpha beta", "second"]
        );

        present_in_world(app.world_mut(), view(2, "alpha beta  \nupdated\nthird"));
        app.update();
        let revised = semantics(app.world_mut());
        assert_eq!(revised[0], original[0]);
        assert_eq!(revised[1], (original[1].0, "updated".to_owned()));
        assert_eq!(revised[2].1, "third");

        present_in_world(app.world_mut(), view(3, "alpha beta"));
        app.update();
        assert_eq!(semantics(app.world_mut()), vec![original[0].clone()]);
    }

    #[test]
    fn semantic_snapshot_keeps_surviving_rows_and_drops_removed_rows() {
        let mut app = headless_app();
        let mut present = |sequence, data: &str| {
            present_in_world(
                app.world_mut(),
                SessionView {
                    sequence,
                    data: data.to_owned(),
                    surface: None,
                },
            );
            app.update();
            screen_semantic_snapshot(app.world_mut()).unwrap()
        };

        let first = present(1, "first\nsecond");
        assert_eq!(first.nodes.len(), 3);
        let root = first.tree.as_ref().unwrap().root;
        let first_row = first.nodes[1].0;
        let removed_row = first.nodes[2].0;
        assert_eq!(first.focus, root);
        assert_eq!(first.nodes[0].1.children(), [first_row, removed_row]);
        assert_eq!(first.nodes[1].1.value(), Some("first"));

        let second = present(2, "revised");
        assert_eq!(second.tree.as_ref().unwrap().root, root);
        assert_eq!(second.nodes[0].1.children(), [first_row]);
        assert_eq!(second.nodes[1].0, first_row);
        assert_eq!(second.nodes[1].1.value(), Some("revised"));
        assert!(second.nodes.iter().all(|(id, _)| *id != removed_row));
    }


    #[test]
    fn incremental_semantic_rows_emit_only_changes_and_parent_removals() {
        let mut app = headless_app();
        let mut updates = ScreenSemanticUpdates::default();
        let mut present = |sequence, data: &str| {
            present_in_world(
                app.world_mut(),
                SessionView {
                    sequence,
                    data: data.to_owned(),
                    surface: None,
                },
            );
            app.update();
            updates.update(app.world_mut())
        };
        let first = present(1, "first\\nsecond").unwrap();
        let root = first.tree.as_ref().unwrap().root;
        let row1 = first.nodes[1].0;
        let row2 = first.nodes[2].0;
        assert_eq!(first.nodes.len(), 3);
        assert!(present(2, "first\\nsecond").is_none());

        let edit = present(3, "first\\nrevised").unwrap();
        assert!(edit.tree.is_none());
        assert_eq!(edit.focus, root);
        assert_eq!(edit.nodes.len(), 1);
        assert_eq!(edit.nodes[0].0, row2);
        assert_eq!(edit.nodes[0].1.value(), Some("revised"));

        let add = present(4, "first\\nrevised\\nthird").unwrap();
        assert!(add.tree.is_none());
        assert_eq!(add.nodes.len(), 2);
        assert_eq!(add.nodes[0].0, root);
        let third = add.nodes[1].0;
        assert_eq!(add.nodes[0].1.children(), [row1, row2, third]);
        assert_eq!(add.nodes[1].1.value(), Some("third"));

        let remove = present(5, "first").unwrap();
        assert!(remove.tree.is_none());
        assert_eq!(remove.nodes.len(), 1);
        assert_eq!(remove.nodes[0].0, root);
        assert_eq!(remove.nodes[0].1.children(), [row1]);
        assert!(present(6, "first").is_none());
        drop(present);
        updates.reset();
        let initial = updates.update(app.world_mut()).unwrap();
        assert!(initial.tree.is_some());
        assert_eq!(initial.nodes.len(), 2);
    }

    #[test]
    fn renderer_clears_rows_when_the_view_is_removed() {
        let mut app = headless_app();
        app.update();
        present_in_world(app.world_mut(), screen_view());
        app.update();
        app.world_mut().resource_mut::<PresentedView>().0 = None;
        app.update();
        let mut query = app.world_mut().query::<&ScreenRow>();
        assert_eq!(query.iter(app.world()).count(), 0);
    }

    #[test]
    fn a_trusted_form_renders_widget_lines_not_its_text_projection() {
        let mut app = headless_app();
        app.update();
        let mut state = crate::session::SessionState::default();
        state
            .apply_server_frame(serde_json::json!({
                "type": "view", "sequence": 9, "data": "fallback",
                "surface": {"kind": "form", "version": 1, "form_id": "signup",
                    "presentation_token": "0123456789abcdef0123456789abcdef",
                    "title": "Sign up",
                    "fields": [{"kind": "text", "id": "name", "label": "Name",
                                "required": true, "max_length": 40}],
                    "actions": [{"id": "submit", "label": "Send"},
                                {"id": "cancel", "label": "Cancel", "kind": "cancel"}]},
                "view_revision": 0
            }))
            .unwrap();
        let view = state.view().unwrap().clone();

        let mut form = PresentedForm::default();
        form.apply_view(&view);
        assert!(form.0.active().is_some(), "form must be trusted");
        app.world_mut().insert_resource(form);
        present_in_world(app.world_mut(), view);
        app.update();

        let mut query = app.world_mut().query::<&TextSpan>();
        let spans: Vec<String> = query.iter(app.world()).map(|span| span.0.clone()).collect();
        assert_eq!(
            spans,
            vec![
                "Sign up".to_string(),
                "Name * [text, max 40]".to_string(),
                "[submit]".to_string(),
                "[cancel] (cancel)".to_string(),
            ]
        );
    }

    #[test]
    fn an_untrusted_form_falls_back_to_its_text_projection() {
        let mut app = headless_app();
        app.update();
        let mut state = crate::session::SessionState::default();
        state
            .apply_server_frame(serde_json::json!({
                "type": "view", "sequence": 11, "data": "fallback",
                "surface": {"kind": "form", "version": 1, "form_id": "pick",
                    "presentation_token": "0123456789abcdef0123456789abcdef",
                    "title": "Pick",
                    "fields": [{"kind": "text", "id": "name", "label": "Name",
                                "required": true, "max_length": 40}],
                    "actions": [{"id": "submit", "label": "Send"}]},
                "view_revision": 0
            }))
            .unwrap();
        let view = state.view().unwrap().clone();
        // A presenter whose manifest has no text entry cannot collect the
        // text field, so the form is not trusted and renders as text.
        let mut form = PresentedForm(crate::form::FormPresenter::with_manifest(
            serde_json::json!({
                "keys": 0, "encoder": false, "pointer": false, "text_entry": "none",
            }),
        ));
        form.apply_view(&view);
        assert!(form.0.active().is_none());
        app.world_mut().insert_resource(form);
        present_in_world(app.world_mut(), view);
        app.update();
        let mut query = app.world_mut().query::<&TextSpan>();
        let spans: Vec<String> = query.iter(app.world()).map(|span| span.0.clone()).collect();
        assert_eq!(
            spans,
            vec![
                "Pick".to_string(),
                "1. Name (text, max 40)".to_string(),
                "1. Send".to_string(),
            ]
        );
    }

    #[test]
    fn screen_grid_and_presented_resource_query_helpers_reflect_state() {
        let empty = ScreenGrid::from_text("");
        assert!(empty.is_empty());
        assert_eq!(empty.row_count(), 0);
        assert_eq!(empty.cell_count(), 0);
        assert!(empty.row(0).is_none());
        assert!(!empty.has_bold_cells());

        let view = screen_view();
        let grid = ScreenGrid::from_view(&view);
        assert!(!grid.is_empty());
        assert_eq!(grid.row_count(), 1);
        assert_eq!(grid.cell_count(), 2);
        assert_eq!(grid.row(0).map(<[RenderCell]>::len), Some(2));
        assert!(grid.row(1).is_none());
        assert!(grid.has_bold_cells());

        let mut presented = PresentedView::default();
        assert!(!presented.is_present());
        assert_eq!(presented.sequence(), None);
        presented.0 = Some(view);
        assert!(presented.is_present());
        assert_eq!(presented.sequence(), Some(7));

        let form = PresentedForm::default();
        assert!(!form.is_active());
    }

    #[test]
    fn render_cell_preserves_italic_strike_dim_and_opacity_into_spans() {
        let mut app = headless_app();
        app.update();
        let mut state = crate::session::SessionState::default();
        state
            .apply_server_frame(serde_json::json!({
                "type": "view", "sequence": 12, "data": "fallback",
                "surface": {
                    "kind": "screen",
                    "version": 1,
                    "width": 2,
                    "height": 1,
                    "cells": [
                        {
                            "symbol": "x", "fg": 15, "bg": 0, "bold": false,
                            "italic": true, "strike": true, "dim": false, "opacity": 50,
                            "columns": 1
                        },
                        {
                            "symbol": "y", "fg": 15, "bg": 0, "bold": true,
                            "italic": false, "strike": false, "dim": true,
                            "columns": 1
                        }
                    ]
                },
                "view_revision": 0
            }))
            .unwrap();
        let view = state.view().unwrap().clone();
        present_in_world(app.world_mut(), view);
        app.update();

        let mut query = app
            .world_mut()
            .query::<(&TextSpan, &TextColor, &CellStyleFlags)>();
        let mut spans: Vec<(String, f32, CellStyleFlags)> = query
            .iter(app.world())
            .map(|(span, color, flags)| (span.0.clone(), color.0.alpha(), *flags))
            .collect();
        spans.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(spans.len(), 2);

        assert_eq!(spans[0].0, "x");
        assert!((spans[0].1 - 0.5).abs() < 1e-4);
        assert!(spans[0].2.italic);
        assert!(spans[0].2.strike);
        assert!(!spans[0].2.dim);
        assert_eq!(spans[0].2.opacity, Some(50));

        assert_eq!(spans[1].0, "y");
        assert!((spans[1].1 - 0.65).abs() < 1e-4);
        assert!(spans[1].2.bold);
        assert!(spans[1].2.dim);
        assert_eq!(spans[1].2.opacity, None);
    }

    #[test]
    fn semantic_table_state_honors_parse_table_caps_sort_filter_search_and_default_sort() {
        let surface = parse_surface(
            r#"{
                "kind": "semantic",
                "version": 1,
                "title": "Leaderboard",
                "root": {
                    "kind": "table",
                    "attrs": {
                        "sortable": "true",
                        "filterable": "true",
                        "searchable": "true",
                        "default-sort": "Score:desc"
                    },
                    "children": [
                        {
                            "kind": "row",
                            "children": [
                                {"kind": "cell", "attrs": {"kind": "header"}, "text": "Player"},
                                {"kind": "cell", "attrs": {"kind": "header"}, "text": "Score"}
                            ]
                        },
                        {
                            "kind": "row",
                            "children": [
                                {"kind": "cell", "text": "Ada"},
                                {"kind": "cell", "text": "120"}
                            ]
                        },
                        {
                            "kind": "row",
                            "children": [
                                {"kind": "cell", "text": "Grace"},
                                {"kind": "cell", "text": "950"}
                            ]
                        },
                        {
                            "kind": "row",
                            "children": [
                                {"kind": "cell", "text": "Alan"},
                                {"kind": "cell", "text": "400"}
                            ]
                        }
                    ]
                },
                "actions": [{"id": "refresh", "action": "refresh", "label": "Refresh"}]
            }"#,
        )
        .unwrap()
        .expect("semantic surface");

        let WorldSurface::Semantic(ref semantic) = surface else {
            panic!("expected semantic surface");
        };
        let SurfaceSemanticNode::Element(ref table_el) = semantic.root else {
            panic!("expected table element");
        };
        let mut table = SemanticTableState::from_semantic_element(table_el).unwrap();
        assert!(table.caps.sortable);
        assert!(table.caps.filterable);
        assert!(table.caps.searchable);
        assert_eq!(table.caps.default_sort.as_deref(), Some("Score:desc"));

        // Default sort Score:desc -> Grace (950), Alan (400), Ada (120).
        let scores: Vec<&str> = table
            .visible_rows()
            .iter()
            .map(|r| r[1].as_str())
            .collect();
        assert_eq!(scores, vec!["950", "400", "120"]);

        // Re-sort by Player ascending -> Ada, Alan, Grace.
        assert!(table.sort_by_column(0, true));
        let names: Vec<&str> = table
            .visible_rows()
            .iter()
            .map(|r| r[0].as_str())
            .collect();
        assert_eq!(names, vec!["Ada", "Alan", "Grace"]);

        // Filter column 0 for "a" -> Ada, Alan, Grace; search "400" -> Alan only.
        assert!(table.set_filter(0, Some("a".to_owned())));
        assert!(table.set_search(Some("400".to_owned())));
        let filtered: Vec<&str> = table
            .visible_rows()
            .iter()
            .map(|r| r[0].as_str())
            .collect();
        assert_eq!(filtered, vec!["Alan"]);

        // ScreenGrid::from_surface renders Semantic natively with table + actions.
        let grid = ScreenGrid::from_surface(&surface);
        let rendered = grid.text_projection();
        assert!(rendered.contains("Leaderboard"));
        assert!(rendered.contains("Grace"));
        assert!(rendered.contains("[table: sortable filterable searchable]"));
        assert!(rendered.contains("[Refresh]"));
    }

    #[test]
    fn semantic_table_state_mixed_numeric_text_total_order_and_unicode_filter() {
        let mut table = SemanticTableState {
            headers: vec!["Key".to_owned(), "Name".to_owned()],
            rows: vec![
                vec!["2".to_owned(), "Éclair".to_owned()],
                vec!["10".to_owned(), "Café".to_owned()],
                vec!["1a".to_owned(), "Brioche".to_owned()],
                vec!["2".to_owned(), "Crème".to_owned()],
                vec!["NaN".to_owned(), "Tart".to_owned()],
                vec!["inf".to_owned(), "Flan".to_owned()],
            ],
            caps: TableCaps {
                sortable: true,
                filterable: true,
                searchable: true,
                default_sort: None,
                ..TableCaps::default()
            },
            sort_column: Some(0),
            sort_ascending: true,
            column_filters: BTreeMap::new(),
            search_query: None,
        };

        let asc: Vec<&str> = table.visible_rows().iter().map(|r| r[0].as_str()).collect();
        assert_eq!(asc, vec!["2", "2", "10", "1a", "inf", "NaN"]);

        assert!(table.sort_by_column(0, false));
        let desc: Vec<&str> = table.visible_rows().iter().map(|r| r[0].as_str()).collect();
        assert_eq!(desc, vec!["NaN", "inf", "1a", "10", "2", "2"]);

        // Unicode case-insensitive column filter & global search.
        assert!(table.set_filter(1, Some("éclair".to_owned())));
        let filtered: Vec<&str> = table.visible_rows().iter().map(|r| r[1].as_str()).collect();
        assert_eq!(filtered, vec!["Éclair"]);

        assert!(table.set_filter(1, None));
        assert!(table.set_search(Some("CAFÉ".to_owned())));
        let searched: Vec<&str> = table.visible_rows().iter().map(|r| r[1].as_str()).collect();
        assert_eq!(searched, vec!["Café"]);
    }
}

fn compare_table_cells(lhs: &str, rhs: &str) -> std::cmp::Ordering {
    let parse_finite = |s: &str| s.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    match (parse_finite(lhs), parse_finite(rhs)) {
        (Some(l), Some(r)) => l
            .total_cmp(&r)
            .then_with(|| lhs.to_lowercase().cmp(&rhs.to_lowercase()))
            .then_with(|| lhs.cmp(rhs)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => lhs
            .to_lowercase()
            .cmp(&rhs.to_lowercase())
            .then_with(|| lhs.cmp(rhs)),
    }
}
