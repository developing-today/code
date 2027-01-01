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
    App, Children, Color, Commands, Component, Entity, Plugin, PositionType, Query, Res, Resource,
    Startup, Text, TextColor, TextSpan, Update, Val, With, World,
};
use bevy::text::{Font, FontSize, LineHeight, TextFont};
use id::world_presentation::WorldSurface;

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
            columns: 1,
        }
    }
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
    /// runs — the spans a presenter spawns for one row.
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
            for (text, fg, _bg, bold) in ScreenGrid::row_runs(&row) {
                let font = if bold {
                    cell_font().with_font(bold_font.0.clone())
                } else {
                    cell_font()
                };
                parent.spawn((
                    TextSpan::new(text),
                    TextColor(fg),
                    font,
                    LineHeight::Px(CELL_HEIGHT_PX),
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
}
