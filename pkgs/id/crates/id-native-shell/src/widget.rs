//! Bevy widget presentation for validated widget surfaces (#12657 step 2c).
//!
//! Two layers, deliberately separated, mirroring [`crate::scene`]
//! and [`crate::audio`]:
//!
//! - A Bevy-independent render model ([`WidgetModel`]): a validated
//!   [`WidgetSurface`] becomes a control list in document order —
//!   each control stacked on its own row, carrying the kind, label,
//!   action and toggle state the contract prescribes, plus the two
//!   derivations this renderer owns: an accent color per control
//!   (a fixed hue family per kind, lightness stepped
//!   deterministically from the control id) and the focus order
//!   (controls that deliver an action are focusable, display-only
//!   controls are not; focus starts on the first focusable control
//!   and steps with wrap-around). The contract carries no visual or
//!   interactive fields beyond the control description ("a presenter
//!   resolves each action id against the world's own actions and
//!   derives everything interactive from the description"), so every
//!   such choice lives here, in one pure place the tests can pin
//!   without a window or input device.
//! - The Bevy layer ([`WidgetRenderPlugin`]): when the
//!   presented sequence or widget document changes, one entity per control is
//!   rebuilt with the placement the model prescribes, and a focus
//!   system keeps a [`Focused`] marker on exactly the control the
//!   model's focus state names. A view whose surface is not a
//!   widget document (or no view at all) clears the control
//!   entities; shells without this plugin keep presenting the
//!   widget document's text projection through
//!   [`crate::render::ScreenGrid`], exactly as before.
//!
//! The plugin owns presentation state only: capturing keyboard or
//! pointer input, moving the focus with it, and delivering a
//! focused control's named action to the world are later wiring
//! steps that consume these same entities and the model's pure
//! navigation functions ([`WidgetModel::focus_step`]).
//!
//! World input stays on the same contract frames: the plugin only
//! reads [`PresentedView`], which the session loop already feeds.

use bevy::input::keyboard::KeyboardInput;
use bevy::input::{ButtonInput, ButtonState};
use bevy::prelude::{
    App, Changed, Color, Commands, Component, Entity, Has, IntoScheduleConfigs, KeyCode, Local,
    Message, MessageReader, Plugin, Query, Res, ResMut, Resource, Update,
};
use bevy::ui::Interaction;
use id::world_presentation::{WidgetControl, WidgetSurface, WorldSurface};
use serde_json::Value;

use crate::render::PresentedView;
use crate::session::SessionView;

/// The presentation-side kind of one control, from the contract's
/// closed kind set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetControlKind {
    /// An action control (`button`).
    Button,
    /// A stateful control (`toggle`).
    Toggle,
    /// A navigation control (`link`).
    Link,
}

impl WidgetControlKind {
    /// The kind of one contract control.
    #[must_use]
    pub const fn of(control: &WidgetControl) -> Self {
        match control {
            WidgetControl::Button { .. } => Self::Button,
            WidgetControl::Toggle { .. } => Self::Toggle,
            WidgetControl::Link { .. } => Self::Link,
        }
    }
}

/// One control, presentation-ready: the contract's description plus
/// the row, focusability and accent this renderer derives for it.
#[derive(Clone, Debug, PartialEq)]
pub struct WidgetControlModel {
    /// Stable control identifier from the contract document.
    pub id: String,
    /// Human-readable control name from the contract document.
    pub label: String,
    /// The control's kind, from the closed set.
    pub kind: WidgetControlKind,
    /// The world action invoking the control delivers, when it
    /// acts; `None` names a display-only control.
    pub action: Option<String>,
    /// The control's presented state: `Some` for a toggle, `None`
    /// for the stateless kinds.
    pub on: Option<bool>,
    /// The row the control occupies in the stack: its position in
    /// document order, one control per row.
    pub row: usize,
    /// Whether keyboard focus can land on the control: exactly the
    /// controls that deliver an action.
    pub focusable: bool,
    /// Derived accent color (see [`control_color`]).
    pub accent: Color,
}

/// A whole widget document as a presentation model: control models
/// in document order plus where focus starts.
#[derive(Clone, Debug, PartialEq)]
pub struct WidgetModel {
    /// Optional caption naming the control list.
    pub title: Option<String>,
    /// Control models, in the document's order.
    pub controls: Vec<WidgetControlModel>,
    /// Where focus starts: the first focusable control's index, or
    /// `None` when no control delivers an action.
    pub focus_index: Option<usize>,
}

/// FNV-1a over the control id's bytes: the stable hash the accent
/// derivation steps lightness with. Deterministic across runs,
/// platforms and shells — the same document derives the same
/// accents everywhere.
fn id_hash(id: &str) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in id.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// The accent color this renderer derives for one control.
///
/// A fixed hue family per kind (so a control list reads
/// consistently — buttons are blue, toggles green, links violet)
/// with the lightness stepped deterministically by the control
/// id's hash, so same-kind controls stay distinguishable.
#[must_use]
pub fn control_color(kind: WidgetControlKind, id: &str) -> Color {
    let hue = match kind {
        WidgetControlKind::Button => 210.0,
        WidgetControlKind::Toggle => 130.0,
        WidgetControlKind::Link => 265.0,
    };
    let step = f32::from(u8::try_from(id_hash(id) % 5).unwrap_or(0));
    let lightness = step.mul_add(0.05, 0.45);
    Color::hsl(hue, 0.55, lightness)
}

impl WidgetModel {
    /// Presentation model for a validated widget surface. The
    /// surface is expected to have passed [`WidgetSurface::validate`]
    /// (the session seam validates on decode), so the control set
    /// is non-empty and ids unique.
    #[must_use]
    pub fn from_surface(widgets: &WidgetSurface) -> Self {
        let controls: Vec<WidgetControlModel> = widgets
            .controls
            .iter()
            .enumerate()
            .map(|(row, control)| {
                let kind = WidgetControlKind::of(control);
                WidgetControlModel {
                    id: control.id().to_owned(),
                    label: control.label().to_owned(),
                    kind,
                    action: control.action().map(ToOwned::to_owned),
                    on: match control {
                        WidgetControl::Toggle { on, .. } => Some(*on),
                        _ => None,
                    },
                    row,
                    focusable: control.action().is_some(),
                    accent: control_color(kind, control.id()),
                }
            })
            .collect();
        let focus_index = controls.iter().position(|control| control.focusable);
        Self {
            title: widgets.title.clone(),
            controls,
            focus_index,
        }
    }

    /// Presentation model for one session view: `Some` only when
    /// the view carries a widget surface. Every other surface keeps
    /// its existing presentation (text grid / scene / audio).
    #[must_use]
    pub fn from_view(view: &SessionView) -> Option<Self> {
        match view.surface.as_ref() {
            Some(WorldSurface::Widget(widgets)) => Some(Self::from_surface(widgets)),
            _ => None,
        }
    }

    /// The focus position one step from `current` in the given
    /// direction, skipping display-only controls and wrapping
    /// around the ends of the list. `None` when no control is
    /// focusable. This is the pure navigation rule the input
    /// wiring drives; the plugin's focus marker follows it.
    #[must_use]
    pub fn focus_step(&self, current: Option<usize>, forward: bool) -> Option<usize> {
        let count = self.controls.len();
        if count == 0 || !self.controls.iter().any(|control| control.focusable) {
            return None;
        }
        let mut index = match current {
            Some(index) => index % count,
            // Stepping from no focus starts just off the end the
            // step enters from, so the first candidate examined is
            // the list's first (forward) or last (backward) control.
            None if forward => count - 1,
            None => 0,
        };
        loop {
            index = if forward {
                (index + 1) % count
            } else {
                (index + count - 1) % count
            };
            if self.controls[index].focusable {
                return Some(index);
            }
        }
    }

    /// Number of controls in this widget presentation model.
    #[must_use]
    pub fn control_count(&self) -> usize {
        self.controls.len()
    }

    /// Whether this widget presentation model has no controls.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.controls.is_empty()
    }

    /// Number of controls in this model that can receive keyboard focus.
    #[must_use]
    pub fn focusable_count(&self) -> usize {
        self.controls
            .iter()
            .filter(|control| control.focusable)
            .count()
    }

    /// Look up a presented control by its contract `id`.
    #[must_use]
    pub fn control_by_id(&self, id: &str) -> Option<&WidgetControlModel> {
        self.controls.iter().find(|control| control.id == id)
    }

    /// The initially focused control, if any control is focusable.
    #[must_use]
    pub fn focused_control(&self) -> Option<&WidgetControlModel> {
        self.focus_index.and_then(|idx| self.controls.get(idx))
    }

    /// The world action id bound to the control at `index`, if present and actionable.
    #[must_use]
    pub fn action_at(&self, index: usize) -> Option<&str> {
        self.controls
            .get(index)
            .and_then(|control| control.action.as_deref())
    }
}

/// The deterministic example world's widget document.
///
/// The controls of the harbor the scene and audio examples show —
/// start the tour, the harbor lights as a toggle, and the link
/// into the harbor — exercising every kind in the closed set. The
/// example world emits exactly this document, so tests and demos
/// present the same widgets the contract's own tests project.
#[must_use]
pub fn example_widgets() -> WidgetSurface {
    WidgetSurface {
        version: 1,
        title: Some("Harbor Controls".to_owned()),
        controls: vec![
            WidgetControl::Button {
                id: "start".to_owned(),
                label: "Start".to_owned(),
                action: Some("start".to_owned()),
            },
            WidgetControl::Toggle {
                id: "lights".to_owned(),
                label: "Lights".to_owned(),
                action: Some("lights".to_owned()),
                on: true,
            },
            WidgetControl::Link {
                id: "enter".to_owned(),
                label: "Enter the harbor".to_owned(),
                action: "enter_harbor".to_owned(),
            },
        ],
    }
}

/// Marker for one presented control, carrying its contract id.
#[derive(Component, Debug)]
pub struct WidgetControlEntity(pub String);

/// The placement the model prescribed for one presented control.
#[derive(Component, Debug)]
pub struct ControlPlacement {
    /// The control's position in the model's control list.
    pub index: usize,
    /// The row the control occupies in the stack.
    pub row: usize,
    /// The control's kind, from the closed set.
    pub kind: WidgetControlKind,
    /// The world action invoking the control delivers, when it acts.
    pub action: Option<String>,
    /// The control's presented state (`Some` for a toggle).
    pub on: Option<bool>,
    /// Whether keyboard focus can land on the control.
    pub focusable: bool,
    /// The control's derived accent color.
    pub accent: Color,
}

/// Marker kept on exactly the control entity the model's focus
/// state names.
#[derive(Component, Debug)]
pub struct Focused;

/// Outbound action frames emitted by [`WidgetRenderPlugin`] when the user
/// activates a focused control via `Enter`/`Space` or a pointer click.
///
/// The binary drains this resource each frame and forwards every frame to
/// `SessionBridge`, keeping the plugin transport-free and headlessly testable.
#[derive(Debug, Default, Resource)]
pub struct WidgetActionOutbox {
    pending: Vec<Value>,
}

impl WidgetActionOutbox {
    /// Enqueue a contract `input` frame carrying `action` plus a newline.
    pub fn push_action(&mut self, action: &str) {
        let trimmed = action.trim();
        if trimmed.is_empty() {
            return;
        }
        let payload = format!("{trimmed}\n");
        self.pending.push(crate::input_frame(payload.as_bytes()));
    }

    /// Drain all queued outbound action frames in FIFO order.
    pub fn drain(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.pending)
    }

    /// Inspect queued outbound action frames without draining them.
    #[must_use]
    pub fn pending(&self) -> &[Value] {
        &self.pending
    }

    /// Whether no widget action frames are currently queued.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}

/// Pointer click targeting a widget control by its contract `control_id`.
#[derive(Clone, Debug, Message, PartialEq, Eq)]
pub struct WidgetPointerClick {
    /// Contract id of the clicked control.
    pub control_id: String,
}

/// The focus state of the currently presented widget view.
#[derive(Debug, Resource)]
pub struct WidgetFocus {
    /// The focused control's index, when any control is focusable.
    pub(crate) current: Option<usize>,
}

impl WidgetFocus {
    /// Index of the currently focused control, if any.
    #[must_use]
    pub const fn current(&self) -> Option<usize> {
        self.current
    }
}

/// The widget presentation model currently mounted in the world.
#[derive(Debug, Resource)]
struct PresentedWidgetModel(WidgetModel);

/// Bevy plugin: presents the widget surface of [`PresentedView`]
/// as placed control entities, handles keyboard focus navigation
/// (`Tab`/`Shift+Tab`/`ArrowUp`/`ArrowDown`), activation (`Enter`/`Space`),
/// and pointer clicks, queuing contract `input` frames in
/// [`WidgetActionOutbox`].
///
/// Register alongside [`crate::render::ShellRenderPlugin`] (which
/// owns the `PresentedView` resource). The systems only manage
/// components, messages and resources, so tests can run the plugin under
/// `MinimalPlugins` headlessly.
#[derive(Debug)]
pub struct WidgetRenderPlugin;

impl Plugin for WidgetRenderPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WidgetActionOutbox>()
            .add_message::<KeyboardInput>()
            .add_message::<WidgetPointerClick>()
            .add_systems(
                Update,
                (rebuild_widgets, handle_widget_input, mark_focused).chain(),
            );
    }
}

/// Rebuild entities when the sequence or the actual widget document changes.
/// A view update may replace its document without advancing the durable
/// world sequence. Transfer focus only to an unchanged actionable binding;
/// non-widget views always clear old widget entities and focus.
#[allow(clippy::needless_pass_by_value)]
fn rebuild_widgets(
    presented: Res<'_, PresentedView>,
    mut last_widgets: Local<'_, Option<(u64, WidgetSurface)>>,
    focus: Option<Res<'_, WidgetFocus>>,
    control_entities: Query<'_, '_, (Entity, &WidgetControlEntity, &ControlPlacement)>,
    mut commands: Commands<'_, '_>,
) {
    let current = presented.0.as_ref().and_then(|view| {
        let Some(WorldSurface::Widget(widgets)) = view.surface.as_ref() else {
            return None;
        };
        Some((view.sequence, widgets))
    });
    if current == last_widgets.as_ref().map(|(seq, widgets)| (*seq, widgets)) {
        return;
    }
    *last_widgets = current.map(|(seq, widgets)| (seq, widgets.clone()));

    for (entity, _, _) in &control_entities {
        commands.entity(entity).despawn();
    }
    let Some((_, widgets)) = current else {
        commands.remove_resource::<WidgetFocus>();
        commands.remove_resource::<PresentedWidgetModel>();
        return;
    };
    let model = WidgetModel::from_surface(widgets);
    let next_focus = match focus {
        None => model.focus_index,
        Some(focus) => focus.current.and_then(|index| {
            let (_, old_id, old) = control_entities
                .iter()
                .find(|(_, _, placement)| placement.index == index)?;
            let action = old.action.as_deref()?;
            model.controls.iter().position(|control| {
                control.id == old_id.0
                    && control.kind == old.kind
                    && control.action.as_deref() == Some(action)
            })
        }),
    };
    for control in &model.controls {
        commands.spawn((
            WidgetControlEntity(control.id.clone()),
            ControlPlacement {
                index: control.row,
                row: control.row,
                kind: control.kind,
                action: control.action.clone(),
                on: control.on,
                focusable: control.focusable,
                accent: control.accent,
            },
            Interaction::None,
        ));
    }
    commands.insert_resource(PresentedWidgetModel(model));
    commands.insert_resource(WidgetFocus {
        current: next_focus,
    });
}

/// Drive widget focus navigation and action activation from keyboard events
/// (`Tab`/`Shift+Tab`/Up/Down/Enter/Space), [`WidgetPointerClick`] messages,
/// and Bevy UI [`Interaction::Pressed`] clicks.
#[allow(clippy::needless_pass_by_value)]
fn handle_widget_input(
    model: Option<Res<'_, PresentedWidgetModel>>,
    mut focus: Option<ResMut<'_, WidgetFocus>>,
    mut keys: MessageReader<'_, '_, KeyboardInput>,
    held: Option<Res<'_, ButtonInput<KeyCode>>>,
    mut clicks: MessageReader<'_, '_, WidgetPointerClick>,
    interactions: Query<
        '_,
        '_,
        (&WidgetControlEntity, &ControlPlacement, &Interaction),
        Changed<Interaction>,
    >,
    mut outbox: ResMut<'_, WidgetActionOutbox>,
) {
    let (Some(model), Some(focus)) = (model, focus.as_deref_mut()) else {
        // Drain unread input events so they do not replay when a widget view opens later.
        let _ = keys.read().count();
        let _ = clicks.read().count();
        return;
    };

    let shift_held = held.as_deref().is_some_and(|keys| {
        keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight])
    });
    for press in keys.read() {
        if press.state != ButtonState::Pressed {
            continue;
        }
        match press.key_code {
            KeyCode::Tab => {
                focus.current = model.0.focus_step(focus.current, !shift_held);
            }
            KeyCode::ArrowDown => {
                focus.current = model.0.focus_step(focus.current, true);
            }
            KeyCode::ArrowUp => {
                focus.current = model.0.focus_step(focus.current, false);
            }
            KeyCode::Enter | KeyCode::Space => {
                if let Some(action) = focus
                    .current
                    .and_then(|idx| model.0.action_at(idx))
                {
                    outbox.push_action(action);
                }
            }
            _ => {}
        }
    }

    for click in clicks.read() {
        if let Some(control) = model.0.control_by_id(&click.control_id) {
            if control.focusable {
                focus.current = Some(control.row);
            }
            if let Some(action) = control.action.as_deref() {
                outbox.push_action(action);
            }
        }
    }

    for (_tag, placement, interaction) in &interactions {
        if *interaction == Interaction::Pressed {
            if placement.focusable {
                focus.current = Some(placement.index);
            }
            if let Some(action) = placement.action.as_deref() {
                outbox.push_action(action);
            }
        }
    }
}

/// Keep the [`Focused`] marker on exactly the control entity the
/// focus state names.
#[allow(clippy::needless_pass_by_value)]
fn mark_focused(
    focus: Option<Res<'_, WidgetFocus>>,
    controls: Query<'_, '_, (Entity, &ControlPlacement, Has<Focused>)>,
    mut commands: Commands<'_, '_>,
) {
    let Some(focus) = focus else {
        return;
    };
    for (entity, placement, marked) in &controls {
        let focused = focus.current == Some(placement.index);
        if focused && !marked {
            commands.entity(entity).insert(Focused);
        }
        if !focused && marked {
            commands.entity(entity).remove::<Focused>();
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::render::{ScreenGrid, ShellRenderPlugin};
    use bevy::prelude::{MinimalPlugins, With};

    /// A session view carrying the example widgets, built through
    /// the same server-frame seam the session loop feeds.
    fn widget_view(sequence: u64) -> SessionView {
        widget_view_with(sequence, example_widgets())
    }

    fn widget_view_with(sequence: u64, widgets: WidgetSurface) -> SessionView {
        let mut surface = serde_json::to_value(widgets).unwrap();
        surface["kind"] = serde_json::json!("widget");
        let mut state = crate::session::SessionState::default();
        state
            .apply_server_frame(serde_json::json!({
                "type": "view", "sequence": sequence, "data": "fallback",
                "surface": surface,
                "view_revision": sequence
            }))
            .unwrap();
        state.view().unwrap().clone()
    }

    fn text_view(sequence: u64) -> SessionView {
        let mut state = crate::session::SessionState::default();
        state
            .apply_server_frame(serde_json::json!({
                "type": "view", "sequence": sequence, "data": "plain",
                "view_revision": 0
            }))
            .unwrap();
        state.view().unwrap().clone()
    }

    /// Headless app: the render plugin (owns `PresentedView`) plus
    /// the widget plugin.
    fn widget_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(ShellRenderPlugin)
            .add_plugins(WidgetRenderPlugin);
        app
    }

    #[test]
    fn example_widgets_are_valid_and_the_model_is_deterministic() {
        let widgets = example_widgets();
        widgets.validate().unwrap();
        assert_eq!(widgets, example_widgets());
        assert_eq!(
            WidgetModel::from_surface(&widgets),
            WidgetModel::from_surface(&example_widgets())
        );
    }

    #[test]
    fn model_stacks_controls_in_document_order_with_their_state() {
        let model = WidgetModel::from_surface(&example_widgets());
        let ids: Vec<&str> = model.controls.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["start", "lights", "enter"]);
        let rows: Vec<usize> = model.controls.iter().map(|c| c.row).collect();
        assert_eq!(rows, [0, 1, 2]);
        // Only the toggle carries state; the kinds round-trip.
        let states: Vec<Option<bool>> = model.controls.iter().map(|c| c.on).collect();
        assert_eq!(states, [None, Some(true), None]);
        let kinds: Vec<WidgetControlKind> = model.controls.iter().map(|c| c.kind).collect();
        assert_eq!(
            kinds,
            [
                WidgetControlKind::Button,
                WidgetControlKind::Toggle,
                WidgetControlKind::Link
            ]
        );
        // Every example control acts, so every one is focusable and
        // focus starts on the first.
        assert!(model.controls.iter().all(|c| c.focusable));
        assert_eq!(model.focus_index, Some(0));
    }

    #[test]
    fn display_only_controls_are_not_focusable_and_focus_skips_them() {
        let mut widgets = example_widgets();
        widgets.controls.insert(
            1,
            WidgetControl::Button {
                id: "about".to_owned(),
                label: "About".to_owned(),
                action: None,
            },
        );
        let model = WidgetModel::from_surface(&widgets);
        assert!(!model.controls[1].focusable);
        // Focus steps over the display-only control in both
        // directions.
        assert_eq!(model.focus_step(Some(0), true), Some(2));
        assert_eq!(model.focus_step(Some(2), false), Some(0));
    }

    #[test]
    fn focus_steps_wrap_around_and_start_from_the_ends() {
        let model = WidgetModel::from_surface(&example_widgets());
        assert_eq!(model.focus_step(Some(0), true), Some(1));
        assert_eq!(model.focus_step(Some(2), true), Some(0));
        assert_eq!(model.focus_step(Some(0), false), Some(2));
        assert_eq!(model.focus_step(None, true), Some(0));
        assert_eq!(model.focus_step(None, false), Some(2));

        // A document whose controls are all display-only has no
        // focus at all.
        let display_only = WidgetSurface {
            version: 1,
            title: None,
            controls: vec![WidgetControl::Button {
                id: "about".to_owned(),
                label: "About".to_owned(),
                action: None,
            }],
        };
        let model = WidgetModel::from_surface(&display_only);
        assert_eq!(model.focus_index, None);
        assert_eq!(model.focus_step(None, true), None);
        assert_eq!(model.focus_step(Some(0), true), None);
    }

    #[test]
    fn accents_are_kind_families_stepped_by_id() {
        // Same kind and id: identical accent (determinism).
        assert_eq!(
            control_color(WidgetControlKind::Button, "start"),
            control_color(WidgetControlKind::Button, "start")
        );
        // The kind families differ for the same id.
        assert_ne!(
            control_color(WidgetControlKind::Button, "start"),
            control_color(WidgetControlKind::Toggle, "start")
        );
        assert_ne!(
            control_color(WidgetControlKind::Toggle, "start"),
            control_color(WidgetControlKind::Link, "start")
        );
    }

    #[test]
    fn from_view_only_accepts_widget_surfaces() {
        assert!(WidgetModel::from_view(&widget_view(3)).is_some());
        assert!(WidgetModel::from_view(&text_view(4)).is_none());
    }

    #[test]
    fn widget_view_spawns_one_entity_per_control() {
        let mut app = widget_app();
        app.update();
        crate::render::present_in_world(app.world_mut(), widget_view(5));
        app.update();

        let mut query = app
            .world_mut()
            .query::<(&WidgetControlEntity, &ControlPlacement)>();
        let spawned: Vec<(String, usize, Option<bool>)> = query
            .iter(app.world())
            .map(|(tag, placement)| (tag.0.clone(), placement.row, placement.on))
            .collect();
        assert_eq!(spawned.len(), 3);
        let lights = spawned.iter().find(|(id, _, _)| id == "lights").unwrap();
        assert_eq!(lights.1, 1);
        assert_eq!(lights.2, Some(true));
        let start = spawned.iter().find(|(id, _, _)| id == "start").unwrap();
        assert_eq!(start.1, 0);
        assert_eq!(start.2, None);
    }

    #[test]
    fn the_first_actionable_control_is_focused_once_presented() {
        let mut app = widget_app();
        app.update();
        crate::render::present_in_world(app.world_mut(), widget_view(5));
        app.update();

        let mut query = app
            .world_mut()
            .query::<(&WidgetControlEntity, Has<Focused>)>();
        let states: Vec<(String, bool)> = query
            .iter(app.world())
            .map(|(tag, focused)| (tag.0.clone(), focused))
            .collect();
        assert_eq!(states.len(), 3);
        assert!(states.iter().find(|(id, _)| id == "start").unwrap().1);
        assert!(!states.iter().find(|(id, _)| id == "lights").unwrap().1);
        assert!(!states.iter().find(|(id, _)| id == "enter").unwrap().1);
    }

    fn focused_ids(app: &mut App) -> Vec<String> {
        let mut query = app
            .world_mut()
            .query_filtered::<&WidgetControlEntity, With<Focused>>();
        query.iter(app.world()).map(|tag| tag.0.clone()).collect()
    }

    #[test]
    fn refreshed_widgets_preserve_focus_on_the_same_binding_after_reorder() {
        let mut app = widget_app();
        app.update();
        crate::render::present_in_world(app.world_mut(), widget_view(5));
        app.update();
        app.world_mut().resource_mut::<WidgetFocus>().current = Some(1);
        app.update();
        assert_eq!(focused_ids(&mut app), ["lights"]);

        let mut refresh = example_widgets();
        refresh.controls.reverse();
        refresh.controls.rotate_left(1);
        crate::render::present_in_world(app.world_mut(), widget_view_with(6, refresh));
        app.update();
        assert_eq!(focused_ids(&mut app), ["lights"]);
        assert_eq!(app.world().resource::<WidgetFocus>().current, Some(0));
    }

    #[test]
    fn refreshed_widgets_do_not_focus_a_replacement_command_with_the_same_id() {
        let mut app = widget_app();
        app.update();
        crate::render::present_in_world(app.world_mut(), widget_view(5));
        app.update();
        assert_eq!(focused_ids(&mut app), ["start"]);

        let mut refresh = example_widgets();
        refresh.controls[0] = WidgetControl::Button {
            id: "start".to_owned(),
            label: "Stop".to_owned(),
            action: Some("stop".to_owned()),
        };
        crate::render::present_in_world(app.world_mut(), widget_view_with(6, refresh));
        app.update();
        assert!(focused_ids(&mut app).is_empty());
        assert_eq!(app.world().resource::<WidgetFocus>().current, None);

        crate::render::present_in_world(app.world_mut(), widget_view(7));
        app.update();
        assert!(focused_ids(&mut app).is_empty());
    }

    #[test]
    fn a_same_sequence_refresh_replaces_stale_actions_without_churning_identical_views() {
        let mut app = widget_app();
        app.update();
        crate::render::present_in_world(app.world_mut(), widget_view(5));
        app.update();
        let start_control = |app: &mut App| {
            let mut query = app
                .world_mut()
                .query::<(Entity, &WidgetControlEntity, &ControlPlacement)>();
            query
                .iter(app.world())
                .find(|(_, tag, _)| tag.0 == "start")
                .map(|(entity, _, placement)| (entity, placement.action.clone()))
                .unwrap()
        };
        let original = start_control(&mut app);
        crate::render::present_in_world(app.world_mut(), widget_view(5));
        app.update();
        assert_eq!(start_control(&mut app), original);

        let mut refresh = example_widgets();
        refresh.controls[0] = WidgetControl::Button {
            id: "start".to_owned(),
            label: "Stop".to_owned(),
            action: Some("stop".to_owned()),
        };
        crate::render::present_in_world(app.world_mut(), widget_view_with(5, refresh));
        app.update();
        let (new_entity, new_action) = start_control(&mut app);
        assert_ne!(new_entity, original.0);
        assert_eq!(new_action.as_deref(), Some("stop"));
        assert!(focused_ids(&mut app).is_empty());
    }

    #[test]
    fn a_non_widget_view_clears_the_control_entities() {
        let mut app = widget_app();
        app.update();
        crate::render::present_in_world(app.world_mut(), widget_view(5));
        app.update();
        crate::render::present_in_world(app.world_mut(), text_view(5));
        app.update();
        let mut query = app.world_mut().query::<&WidgetControlEntity>();
        assert_eq!(query.iter(app.world()).count(), 0);
    }

    #[test]
    fn shells_without_the_widget_plugin_keep_the_text_projection() {
        // Parity: the text grid still presents a widget document as
        // its deterministic text projection — the fallback every
        // shell without a widget presenter shows.
        let surface = WorldSurface::Widget(example_widgets());
        let grid = ScreenGrid::from_surface(&surface);
        assert_eq!(grid.text_projection(), example_widgets().text_projection());
    }

    #[test]
    fn widget_model_query_helpers_inspect_controls_focus_and_actions() {
        let model = WidgetModel::from_surface(&example_widgets());
        assert_eq!(model.control_count(), 3);
        assert!(!model.is_empty());
        assert_eq!(model.focusable_count(), 3);
        assert_eq!(model.control_by_id("lights").unwrap().on, Some(true));
        assert!(model.control_by_id("missing").is_none());
        assert_eq!(model.focused_control().unwrap().id, "start");
        assert_eq!(model.action_at(0), Some("start"));
        assert_eq!(model.action_at(2), Some("enter_harbor"));
        assert_eq!(model.action_at(99), None);

        let display_only = WidgetSurface {
            version: 1,
            title: None,
            controls: vec![WidgetControl::Button {
                id: "info".to_owned(),
                label: "Info".to_owned(),
                action: None,
            }],
        };
        let passive = WidgetModel::from_surface(&display_only);
        assert_eq!(passive.control_count(), 1);
        assert_eq!(passive.focusable_count(), 0);
        assert!(passive.focused_control().is_none());
        assert_eq!(passive.action_at(0), None);
    }

    fn key_press(key_code: KeyCode) -> KeyboardInput {
        KeyboardInput {
            key_code,
            logical_key: bevy::input::keyboard::Key::Unidentified(
                bevy::input::keyboard::NativeKey::Unidentified,
            ),
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        }
    }

    #[test]
    fn keyboard_navigation_and_enter_space_emit_action_frames() {
        let mut app = widget_app();
        app.init_resource::<ButtonInput<KeyCode>>();
        app.update();
        crate::render::present_in_world(app.world_mut(), widget_view(5));
        app.update();
        assert_eq!(focused_ids(&mut app), ["start"]);

        // Tab advances focus from "start" -> "lights".
        app.world_mut().write_message(key_press(KeyCode::Tab));
        app.update();
        assert_eq!(focused_ids(&mut app), ["lights"]);

        // Enter emits the focused control's action ("lights\n").
        app.world_mut().write_message(key_press(KeyCode::Enter));
        app.update();
        let emitted = app.world_mut().resource_mut::<WidgetActionOutbox>().drain();
        assert_eq!(emitted, vec![crate::input_frame(b"lights\n")]);

        // Shift+Tab moves focus backward ("lights" -> "start").
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ShiftLeft);
        app.world_mut().write_message(key_press(KeyCode::Tab));
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::ShiftLeft);
        assert_eq!(focused_ids(&mut app), ["start"]);

        // ArrowUp wraps around ("start" -> "enter") and Space triggers "enter_harbor\n".
        app.world_mut().write_message(key_press(KeyCode::ArrowUp));
        app.update();
        assert_eq!(focused_ids(&mut app), ["enter"]);

        app.world_mut().write_message(key_press(KeyCode::Space));
        app.update();
        let emitted = app.world_mut().resource_mut::<WidgetActionOutbox>().drain();
        assert_eq!(emitted, vec![crate::input_frame(b"enter_harbor\n")]);
    }

    #[test]
    fn pointer_click_focuses_control_and_emits_action_frame() {
        let mut app = widget_app();
        app.update();
        crate::render::present_in_world(app.world_mut(), widget_view(5));
        app.update();
        assert_eq!(focused_ids(&mut app), ["start"]);

        app.world_mut().write_message(WidgetPointerClick {
            control_id: "enter".to_owned(),
        });
        app.update();
        assert_eq!(focused_ids(&mut app), ["enter"]);
        let emitted = app.world_mut().resource_mut::<WidgetActionOutbox>().drain();
        assert_eq!(emitted, vec![crate::input_frame(b"enter_harbor\n")]);
    }
}
