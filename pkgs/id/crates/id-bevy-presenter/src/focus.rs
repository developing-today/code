//! A synthetic, public-only focus tour for the desktop presenter simulator.

use std::time::Duration;

use bevy::input::ButtonInput;
use bevy::prelude::{
    App, Color, Commands, Component, Gamepad, GamepadButton, KeyCode, Local, Message,
    MessageWriter, Plugin, Query, Res, ResMut, Resource, Sprite, Startup, Text2d, TextColor,
    TextFont, Transform, Update, Vec2, Window,
};

/// One control in the public projection's focus grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    /// Preview the public support action.
    Support,
    /// Preview the public pass action.
    Pass,
    /// Open the proposal details preview.
    Details,
    /// Open the published results preview.
    Results,
}

impl FocusTarget {
    const ALL: [Self; 4] = [Self::Support, Self::Pass, Self::Details, Self::Results];

    /// The public label shown for this control.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Support => "Support",
            Self::Pass => "Pass",
            Self::Details => "Details",
            Self::Results => "Results",
        }
    }

    const fn from_index(index: usize) -> Self {
        Self::ALL[index % Self::ALL.len()]
    }

    const fn index(self) -> usize {
        match self {
            Self::Support => 0,
            Self::Pass => 1,
            Self::Details => 2,
            Self::Results => 3,
        }
    }
}

/// An observable focus transition in the synthetic Bevy focus tour.
///
/// This is local presenter instrumentation, not a version-1 shell wire frame.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusChanged {
    /// Previously focused control.
    pub from: FocusTarget,
    /// Newly focused control.
    pub to: FocusTarget,
}

/// A non-pointer action accepted by the focus tour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusInput {
    /// Move focus one row up.
    Up,
    /// Move focus one row down.
    Down,
    /// Move focus one column left.
    Left,
    /// Move focus one column right.
    Right,
    /// Preview the focused control.
    Select,
    /// Return to the initial focus and clear the preview.
    Back,
}

/// State of the single synthetic public projection controlled by a companion.
///
/// Approval is a bounded, locally enforced window: the fixed public projection
/// stays visible from the approval instant on, but synthetic actions are
/// accepted only during `[approved_at, approved_at + APPROVAL_TTL)`. Expiry is
/// derived from the simulated clock, so it needs neither a network nor a
/// wall-clock sleep. This simulator deliberately has no account, voter, or
/// private-session data.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompanionProjection {
    approved_at: Option<Duration>,
    accepted_actions: usize,
}

impl CompanionProjection {
    /// How long one explicit approval authorises synthetic public actions.
    ///
    /// The window is half-open: an action is accepted at the approval instant
    /// and denied at or after `approve_at + APPROVAL_TTL`.
    pub const APPROVAL_TTL: Duration = Duration::from_secs(5 * 60);

    /// Explicitly approve the one public projection at simulated time `now`.
    pub fn approve_at(&mut self, now: Duration) {
        self.approved_at = Some(now);
    }

    /// The instant at which the current approval expires, if any.
    #[must_use]
    pub fn approval_deadline(&self) -> Option<Duration> {
        self.approved_at.map(|at| at + Self::APPROVAL_TTL)
    }

    /// Whether the shared display may accept a synthetic public action at
    /// simulated time `now`.
    ///
    /// Returns `true` only while an explicit approval is active, i.e. strictly
    /// inside `[approved_at, approved_at + APPROVAL_TTL)`.
    pub fn action_at(&mut self, now: Duration) -> bool {
        if !self.authorised_at(now) {
            return false;
        }
        self.accepted_actions += 1;
        true
    }

    /// Disconnect the companion and revoke its approval.
    ///
    /// A disconnect hides the fixed projection; local expiry does not.
    pub fn disconnect(&mut self) {
        self.approved_at = None;
    }

    /// The only content made available to the shared display at simulated
    /// time `now`.
    ///
    /// The fixed projection stays visible from the approval instant on,
    /// including after the approval expires; only a disconnect hides it.
    #[must_use]
    pub fn shared_projection_at(&self, now: Duration) -> Option<&'static str> {
        self.approved_at
            .filter(|&at| at <= now)
            .map(|_| "Community garden schedule")
    }

    /// Whether an explicit approval still authorises actions at `now`.
    fn authorised_at(&self, now: Duration) -> bool {
        self.approved_at
            .is_some_and(|at| at <= now && now < at + Self::APPROVAL_TTL)
    }

    /// Number of accepted synthetic public actions during this simulation.
    #[must_use]
    pub const fn accepted_actions(&self) -> usize {
        self.accepted_actions
    }

    /// Whether an explicit approval has been recorded and not yet disconnected.
    #[must_use]
    pub const fn is_approved(&self) -> bool {
        self.approved_at.is_some()
    }

    /// Whether the companion approval window is currently active at simulated time `now`.
    #[must_use]
    pub fn is_authorised_at(&self, now: Duration) -> bool {
        self.authorised_at(now)
    }

    /// Remaining time until the current approval expires at simulated time `now`, if authorised.
    #[must_use]
    pub fn remaining_approval_at(&self, now: Duration) -> Option<Duration> {
        let deadline = self.approval_deadline()?;
        if self.authorised_at(now) {
            deadline.checked_sub(now)
        } else {
            None
        }
    }
}

/// State of the fixed synthetic public projection shown by the simulator.
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct FocusTour {
    focused: FocusTarget,
    preview: Option<&'static str>,
}

impl Default for FocusTour {
    fn default() -> Self {
        Self {
            focused: FocusTarget::Support,
            preview: None,
        }
    }
}

impl FocusTour {
    /// The currently focused control.
    #[must_use]
    pub const fn focused(&self) -> FocusTarget {
        self.focused
    }

    /// Active preview text for the selected control, if any.
    #[must_use]
    pub const fn preview(&self) -> Option<&'static str> {
        self.preview
    }

    /// Whether a control preview is currently active.
    #[must_use]
    pub const fn is_previewing(&self) -> bool {
        self.preview.is_some()
    }

    /// Reset focus to `FocusTarget::Support` and clear any active preview.
    pub fn reset(&mut self) {
        self.focused = FocusTarget::Support;
        self.preview = None;
    }

    /// A title-bar and terminal fallback that names focus and available actions.
    #[must_use]
    pub fn text_fallback(&self) -> String {
        let mut line = format!(
            "Public projection: Community garden schedule | Focus: {} | Available: arrows or D-pad move, Enter or A previews, Esc or B resets",
            self.focused.label()
        );
        if let Some(preview) = self.preview {
            line.push_str(" | Preview only: ");
            line.push_str(preview);
        }
        line
    }

    /// Apply a control input to the deterministic 2×2 focus grid.
    pub fn input(&mut self, input: FocusInput) {
        if input == FocusInput::Back {
            self.focused = FocusTarget::Support;
            self.preview = None;
            return;
        }
        if input == FocusInput::Select {
            self.preview = Some(match self.focused {
                FocusTarget::Support => "Support",
                FocusTarget::Pass => "Pass",
                FocusTarget::Details => "public proposal details",
                FocusTarget::Results => "published results",
            });
            return;
        }

        let index = self.focused.index();
        let next = match input {
            FocusInput::Up | FocusInput::Down => (index + 2) % FocusTarget::ALL.len(),
            FocusInput::Left | FocusInput::Right => index ^ 1,
            FocusInput::Select | FocusInput::Back => index,
        };
        self.focused = FocusTarget::from_index(next);
        self.preview = None;
    }
}

/// Installs keyboard and gamepad focus input for the simulator.
#[derive(Debug, Clone, Copy, Default)]
pub struct FocusTourPlugin;

impl Plugin for FocusTourPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FocusTour>()
            .add_message::<FocusChanged>()
            .add_systems(Update, read_focus_input)
            .add_systems(Update, sync_window_title);
    }
}

/// Installs the visible Bevy window version of the focus simulator.
#[derive(Debug, Clone, Copy, Default)]
pub struct FocusTourWindowPlugin;

impl Plugin for FocusTourWindowPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FocusTourPlugin)
            .add_systems(Startup, spawn_focus_board)
            .add_systems(Update, sync_focus_board);
    }
}

#[derive(Component)]
struct FocusWidget(FocusTarget);

fn read_focus_input(
    keys: Option<Res<'_, ButtonInput<KeyCode>>>,
    gamepads: Query<'_, '_, &Gamepad>,
    mut tour: ResMut<'_, FocusTour>,
    mut changes: MessageWriter<'_, FocusChanged>,
) {
    let key_input = keys.and_then(|keys| {
        [
            (KeyCode::ArrowUp, FocusInput::Up),
            (KeyCode::ArrowDown, FocusInput::Down),
            (KeyCode::ArrowLeft, FocusInput::Left),
            (KeyCode::ArrowRight, FocusInput::Right),
            (KeyCode::KeyW, FocusInput::Up),
            (KeyCode::KeyS, FocusInput::Down),
            (KeyCode::KeyA, FocusInput::Left),
            (KeyCode::KeyD, FocusInput::Right),
            (KeyCode::Enter, FocusInput::Select),
            (KeyCode::Space, FocusInput::Select),
            (KeyCode::Escape, FocusInput::Back),
            (KeyCode::Backspace, FocusInput::Back),
        ]
        .into_iter()
        .find_map(|(key, input)| keys.just_pressed(key).then_some(input))
    });
    let pad_input = gamepads.iter().find_map(|gamepad| {
        [
            (GamepadButton::DPadUp, FocusInput::Up),
            (GamepadButton::DPadDown, FocusInput::Down),
            (GamepadButton::DPadLeft, FocusInput::Left),
            (GamepadButton::DPadRight, FocusInput::Right),
            (GamepadButton::South, FocusInput::Select),
            (GamepadButton::East, FocusInput::Back),
        ]
        .into_iter()
        .find_map(|(button, input)| gamepad.just_pressed(button).then_some(input))
    });
    if let Some(input) = key_input.or(pad_input) {
        let from = tour.focused();
        tour.input(input);
        let to = tour.focused();
        if from != to {
            changes.write(FocusChanged { from, to });
        }
    }
}

fn sync_window_title(
    tour: Res<'_, FocusTour>,
    mut windows: Query<'_, '_, &mut Window>,
    mut previous_title: Local<'_, String>,
) {
    let title = tour.text_fallback();
    if *previous_title == title {
        return;
    }
    *previous_title = title.clone();
    for mut window in &mut windows {
        window.title.clone_from(&title);
    }
}

fn spawn_focus_board(mut commands: Commands<'_, '_>) {
    commands.spawn((
        Sprite::from_color(Color::srgb(0.10, 0.17, 0.25), Vec2::new(620.0, 440.0)),
        Transform::from_xyz(0.0, 0.0, -1.0),
    ));
    commands.spawn((
        Text2d::new("Community garden schedule"),
        TextFont::from_font_size(34.0),
        TextColor(Color::WHITE),
        Transform::from_xyz(0.0, 155.0, 1.0),
    ));
    commands.spawn((
        Text2d::new("PUBLIC PROJECTION · SAMPLE ONLY"),
        TextFont::from_font_size(18.0),
        TextColor(Color::srgb(0.6, 0.85, 0.95)),
        Transform::from_xyz(0.0, 112.0, 1.0),
    ));
    commands.spawn((
        Text2d::new("Arrows / D-pad move · Enter / A preview · Esc / B reset"),
        TextFont::from_font_size(16.0),
        TextColor(Color::WHITE),
        Transform::from_xyz(0.0, -165.0, 1.0),
    ));

    let positions = [
        (-145.0, 42.0),
        (145.0, 42.0),
        (-145.0, -68.0),
        (145.0, -68.0),
    ];
    for (target, (x, y)) in FocusTarget::ALL.into_iter().zip(positions) {
        commands.spawn((
            FocusWidget(target),
            Sprite::from_color(Color::srgb(0.15, 0.32, 0.52), Vec2::new(250.0, 82.0)),
            Transform::from_xyz(x, y, 0.0),
        ));
        commands.spawn((
            Text2d::new(target.label()),
            TextFont::from_font_size(26.0),
            TextColor(Color::WHITE),
            Transform::from_xyz(x, y, 1.0),
        ));
    }
}

fn sync_focus_board(
    tour: Res<'_, FocusTour>,
    mut widgets: Query<'_, '_, (&FocusWidget, &mut Sprite, &mut Transform)>,
    mut previous_focus: Local<'_, Option<FocusTarget>>,
) {
    if *previous_focus == Some(tour.focused) {
        return;
    }
    *previous_focus = Some(tour.focused);
    for (widget, mut sprite, mut transform) in &mut widgets {
        let focused = widget.0 == tour.focused;
        sprite.color = if focused {
            Color::srgb(0.95, 0.72, 0.12)
        } else {
            Color::srgb(0.15, 0.32, 0.52)
        };
        transform.scale = if focused {
            Vec2::splat(1.08).extend(1.0)
        } else {
            Vec2::ONE.extend(1.0)
        };
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::{CompanionProjection, FocusInput, FocusTarget, FocusTour, FocusTourPlugin};
    use bevy::input::ButtonInput;
    use bevy::prelude::{App, Gamepad, GamepadButton, KeyCode, MinimalPlugins};
    use std::time::Duration;

    #[test]
    fn four_direction_sequence_visits_every_public_control() {
        let mut tour = FocusTour::default();
        let mut visited = vec![tour.focused()];
        for input in [
            FocusInput::Right,
            FocusInput::Down,
            FocusInput::Left,
            FocusInput::Up,
        ] {
            tour.input(input);
            visited.push(tour.focused());
        }
        assert_eq!(
            visited,
            [
                FocusTarget::Support,
                FocusTarget::Pass,
                FocusTarget::Results,
                FocusTarget::Details,
                FocusTarget::Support,
            ],
            "the oracle is the exact ordered tour over all four public controls"
        );
    }

    #[test]
    fn keyboard_input_uses_the_same_focus_grid() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_plugins(FocusTourPlugin);
        app.insert_resource(ButtonInput::<KeyCode>::default());
        app.world_mut().spawn(Gamepad::default());
        app.update();
        for key in [KeyCode::ArrowRight, KeyCode::ArrowDown] {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .release_all();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .clear();
        }
        assert_eq!(
            app.world().resource::<FocusTour>().focused(),
            FocusTarget::Results
        );
    }

    #[test]
    fn dpad_input_uses_the_same_focus_grid() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_plugins(FocusTourPlugin);
        let pad = app.world_mut().spawn(Gamepad::default()).id();
        app.update();
        for button in [GamepadButton::DPadRight, GamepadButton::DPadDown] {
            app.world_mut()
                .get_mut::<Gamepad>(pad)
                .unwrap()
                .digital_mut()
                .press(button);
            app.update();
            app.world_mut()
                .get_mut::<Gamepad>(pad)
                .unwrap()
                .digital_mut()
                .release_all();
            app.world_mut()
                .get_mut::<Gamepad>(pad)
                .unwrap()
                .digital_mut()
                .clear();
        }
        assert_eq!(
            app.world().resource::<FocusTour>().focused(),
            FocusTarget::Results
        );
    }

    #[test]
    fn select_and_back_are_stable_and_the_text_fallback_is_public_only() {
        let mut tour = FocusTour::default();
        tour.input(FocusInput::Right);
        tour.input(FocusInput::Select);
        assert_eq!(tour.focused(), FocusTarget::Pass);
        assert!(tour.text_fallback().contains("Focus: Pass"));
        assert!(tour.text_fallback().contains("Available:"));
        assert!(tour.text_fallback().contains("Preview only: Pass"));
        tour.input(FocusInput::Back);
        assert_eq!(tour.focused(), FocusTarget::Support);
        assert!(!tour.text_fallback().contains("Preview only"));
        for private_term in ["voter", "account", "identity", "history"] {
            assert!(
                !tour
                    .text_fallback()
                    .to_ascii_lowercase()
                    .contains(private_term),
                "the public fallback leaked {private_term}"
            );
        }
    }

    #[test]
    fn focus_tour_preview_and_companion_approval_window_queries() {
        let mut tour = FocusTour::default();
        assert!(!tour.is_previewing());
        assert_eq!(tour.preview(), None);
        tour.input(FocusInput::Down);
        tour.input(FocusInput::Select);
        assert!(tour.is_previewing());
        assert_eq!(tour.preview(), Some("public proposal details"));
        tour.reset();
        assert_eq!(tour.focused(), FocusTarget::Support);
        assert!(!tour.is_previewing());

        let mut projection = CompanionProjection::default();
        assert!(!projection.is_approved());
        assert!(!projection.is_authorised_at(Duration::from_secs(10)));
        assert_eq!(
            projection.remaining_approval_at(Duration::from_secs(10)),
            None
        );

        projection.approve_at(Duration::from_secs(100));
        assert!(projection.is_approved());
        assert!(projection.is_authorised_at(Duration::from_secs(100)));
        assert_eq!(
            projection.remaining_approval_at(Duration::from_secs(160)),
            Some(Duration::from_secs(240))
        );
        assert!(!projection.is_authorised_at(Duration::from_secs(400)));
        assert_eq!(
            projection.remaining_approval_at(Duration::from_secs(400)),
            None
        );

        projection.disconnect();
        assert!(!projection.is_approved());
    }
}
