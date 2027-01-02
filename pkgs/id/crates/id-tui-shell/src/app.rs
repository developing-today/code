//! The TUI shell's session loop, without a terminal or a network
//! (#12818).
//!
//! [`App`] owns the session fold and the input state, and turns each
//! [`Input`] (a host frame, the host closing the stream, or a key) into
//! at most one [`Step`] for the binary to carry out: send a frame,
//! redial, quit, or end with the host's refusal. Keeping this pure
//! means the join, read, act and reconnect workflow is tested by
//! feeding it the recorded sessions, and the binary is only plumbing.
//!
//! While a form is in force, Enter on a chat line that is `/cancel` or
//! a JSON answer sends the form's `form_result` (see [`crate::form`]);
//! any other line is chat.
//!
//! Reconnect follows the v1 history-identity rule through the session:
//! when the host closes the stream the app marks the session as
//! reconnecting, and the next [`App::join_frame`] presents the last
//! applied sequence and resume token. A host that cannot continue
//! contiguously sends a fresh snapshot, and the fold resets.

use id::world_presentation::WorldSurface;
use ratatui::Frame;
use ratatui::layout::Rect;
use serde_json::Value;

use crate::form;
use crate::frames::{self, FrameError};
use crate::keys::{Action, Key, Keys, ROOM_PREFIX};
use crate::present::{self, Panels, SemanticTableView};
use crate::render::{self, Focus};
use crate::session::{Session, SessionError, Update};
use crate::term::ShellMouse;
use crate::term_caps::{AudioHook, GraphicsGate, MouseMode, TerminalCapabilities};

/// Shown in the input line's title while the shell redials.
pub const RECONNECTING: &str = "reconnecting";

/// Something the session loop reacts to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    /// One frame from the host.
    Host(Value),
    /// The host ended the session stream, or it broke.
    HostClosed,
    /// A key from the terminal.
    Key(Key),
    /// A mouse click or scroll event from SGR 1006 mouse tracking.
    Mouse(ShellMouse),
}

/// What the binary should do next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Send this contract-checked frame on the session stream.
    Send(Value),
    /// Redial the host and send [`App::opening_frames`] again.
    Reconnect,
    /// The user quit.
    Quit,
    /// The host refused the session; end with this message.
    End(String),
}

impl Step {
    /// Whether this step ends the session loop rather than continuing it.
    #[must_use]
    pub const fn is_terminal(&self) -> bool {
        matches!(self, Self::Quit | Self::End(_))
    }
}

/// The session loop's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    session: Session,
    keys: Keys,
    capability: String,
    module: Option<frames::ModuleIdentity>,
    joined: bool,
    room_offset: usize,
    chat_offset: usize,
    viewport: Rect,
    caps: TerminalCapabilities,
    pending_bell: bool,
    table_view: Option<SemanticTableView>,
    table_filter_input: bool,
}

impl App {
    /// A session loop that will join with `capability`.
    #[must_use]
    pub fn new(capability: &str) -> Self {
        Self {
            session: Session::new(),
            keys: Keys::new(capability),
            capability: capability.to_owned(),
            module: None,
            joined: false,
            room_offset: 0,
            chat_offset: 0,
            viewport: Rect::new(0, 0, 80, 24),
            caps: TerminalCapabilities {
                ansi: true,
                unicode: true,
                graphics: GraphicsGate::None,
                mouse: MouseMode::Disabled,
                audio: AudioHook::Disabled,
            },
            pending_bell: false,
            table_view: None,
            table_filter_input: false,
        }
    }

    /// A session loop whose every join is bound to `module`, the
    /// program identity the caller verified. A host with an active
    /// module admits only joins that name it (#19253).
    #[must_use]
    pub fn with_module_identity(capability: &str, module: frames::ModuleIdentity) -> Self {
        Self {
            module: Some(module),
            ..Self::new(capability)
        }
    }

    /// Store the negotiated terminal capabilities for rendering, mouse, and audio.
    pub const fn set_capabilities(&mut self, caps: TerminalCapabilities) {
        self.caps = caps;
    }

    /// Active negotiated terminal capabilities.
    #[must_use]
    pub const fn capabilities(&self) -> TerminalCapabilities {
        self.caps
    }

    /// Consume and return whether a terminal BEL (`\x07`) cue should be emitted.
    pub const fn take_pending_bell(&mut self) -> bool {
        let pending = self.pending_bell;
        self.pending_bell = false;
        pending
    }

    /// Active native semantic table view extracted from the current document, if any.
    #[must_use]
    pub const fn table_view(&self) -> Option<&SemanticTableView> {
        self.table_view.as_ref()
    }

    /// Set the active table search query when a semantic table is presented.
    pub fn set_table_search(&mut self, query: impl Into<String>) {
        if let Some(table) = &mut self.table_view {
            table.set_search(query);
        }
    }

    /// Bind the next joins to `module`, or to none. The binary sets
    /// this from the release preflight before each connection's join.
    pub fn set_module_identity(&mut self, module: Option<frames::ModuleIdentity>) {
        self.module = module;
    }

    /// The capability every join and query presents.
    #[must_use]
    pub fn capability(&self) -> &str {
        &self.capability
    }

    /// The module identity the next join names, if any.
    #[must_use]
    pub const fn module_identity(&self) -> Option<&frames::ModuleIdentity> {
        self.module.as_ref()
    }

    /// The folded session.
    #[must_use]
    pub const fn session(&self) -> &Session {
        &self.session
    }

    /// The input state: typed text, focus and status.
    #[must_use]
    pub const fn keys(&self) -> &Keys {
        &self.keys
    }

    /// Whether [`App::opening_frames`] has been emitted for a join.
    #[must_use]
    pub const fn is_joined(&self) -> bool {
        self.joined
    }

    /// The current terminal viewport tracked by the session loop.
    #[must_use]
    pub const fn viewport(&self) -> Rect {
        self.viewport
    }

    /// The current top scroll offset of the room selector panel.
    #[must_use]
    pub const fn room_offset(&self) -> usize {
        self.room_offset
    }

    /// The current bottom scroll offset of the chat panel.
    #[must_use]
    pub const fn chat_offset(&self) -> usize {
        self.chat_offset
    }

    /// Whether the shell is currently showing the reconnecting status.
    #[must_use]
    pub fn is_reconnecting(&self) -> bool {
        self.keys.prompt.status.as_deref() == Some(RECONNECTING)
    }

    /// The `join` for the next connection: fresh the first time, then a
    /// resume from the last applied sequence with the session's resume
    /// token.
    ///
    /// # Errors
    ///
    /// The [`FrameError`] of a capability or token the contract refuses.
    pub fn join_frame(&self) -> Result<Value, FrameError> {
        let (after, resume_token) = if self.joined && !self.session.diverged() {
            (
                Some(self.session.last_sequence()),
                self.session.resume_token(),
            )
        } else {
            (None, None)
        };
        match &self.module {
            Some(module) => frames::join_verified(&self.capability, after, resume_token, module),
            None => frames::join(&self.capability, after, resume_token),
        }
    }

    /// The frames that open a connection: the join, the terminal's size,
    /// and a request for the room records the selector lists. Marks the
    /// session as joined, so the next connection resumes.
    ///
    /// # Errors
    ///
    /// The [`FrameError`] of a frame the contract refuses, such as a
    /// terminal size outside its bounds.
    pub fn opening_frames(&mut self, width: u16, height: u16) -> Result<Vec<Value>, FrameError> {
        let frames = vec![
            self.join_frame()?,
            frames::resize(width.clamp(1, 500), height.clamp(1, 200))?,
            frames::records(&self.capability, Some(ROOM_PREFIX), None)?,
        ];
        self.joined = true;
        self.set_viewport(width, height);
        Ok(frames)
    }

    /// React to one input.
    pub fn handle(&mut self, input: Input) -> Option<Step> {
        self.sync_form_field_count();
        match input {
            Input::Host(frame) => match self.session.apply(&frame) {
                Ok(update) => {
                    self.sync_form_field_count();
                    self.maybe_trigger_audio_bell(&frame);
                    self.sync_semantic_table();
                    if matches!(update, Update::Records | Update::Snapshot) {
                        self.room_offset = 0;
                    }
                    if update == Update::Snapshot {
                        self.chat_offset = 0;
                    }
                    if self.session.diverged() {
                        self.keys.prompt.status = Some(RECONNECTING.to_owned());
                        return Some(Step::Reconnect);
                    }
                    if update == Update::Event {
                        self.session.trim_history();
                        if self.chat_offset > 0 {
                            let (width, _) = render::chat_dimensions(self.viewport);
                            let added = self.session.events().last().map_or(0, |event| {
                                render::wrap_chat_line(
                                    &present::event_line(&self.session, event),
                                    width,
                                )
                                .len()
                            });
                            self.chat_offset = self.chat_offset.saturating_add(added);
                            self.clamp_chat_offset();
                        }
                    }
                    if self.keys.prompt.status.as_deref() == Some(RECONNECTING) {
                        self.keys.prompt.status = None;
                    }
                    None
                }
                Err(SessionError::Refused(message)) => Some(Step::End(message)),
                Err(error) => {
                    self.keys.prompt.status = Some(error.to_string());
                    None
                }
            },
            Input::HostClosed => {
                self.session.begin_reconnect();
                self.keys.prompt.status = Some(RECONNECTING.to_owned());
                Some(Step::Reconnect)
            }
            Input::Mouse(mouse) => {
                self.handle_mouse(mouse);
                None
            }
            Input::Key(key)
                if self.keys.prompt.focus == Focus::Document && self.table_view.is_some() =>
            {
                if self.handle_table_key(&key) {
                    return None;
                }
                match self.keys.handle(key) {
                    Ok(Action::Redraw) => {
                        self.clamp_chat_offset();
                        None
                    }
                    Ok(Action::Send(frame)) => Some(Step::Send(frame)),
                    Ok(Action::Quit) => Some(Step::Quit),
                    Err(error) => {
                        self.keys.prompt.status = Some(error.to_string());
                        None
                    }
                }
            }
            Input::Key(key @ (Key::Up | Key::Down | Key::Enter | Key::Right))
                if self.keys.prompt.focus == Focus::Selector =>
            {
                self.browse_rooms(&key)
            }
            Input::Key(key @ (Key::Up | Key::Down)) if self.keys.prompt.focus == Focus::Chat => {
                self.chat_offset = if key == Key::Up {
                    self.chat_offset.saturating_add(1)
                } else {
                    self.chat_offset.saturating_sub(1)
                };
                self.clamp_chat_offset();
                None
            }
            Input::Key(Key::Enter) if self.answering() => {
                let line = self.keys.prompt.text.clone();
                let answer = form::active(&self.session)
                    .ok_or_else(|| "no form is presented".to_owned())
                    .and_then(|active| form::answer(&active, &line));
                match answer {
                    Ok(frame) => {
                        self.keys.prompt.text.clear();
                        self.keys.prompt.status = None;
                        Some(Step::Send(frame))
                    }
                    Err(why) => {
                        self.keys.prompt.status = Some(why);
                        None
                    }
                }
            }
            Input::Key(key) => {
                let size = if let Key::Resize(width, height) = &key {
                    Some((*width, *height))
                } else {
                    None
                };
                match self.keys.handle(key) {
                    Ok(Action::Redraw) => {
                        self.clamp_chat_offset();
                        None
                    }
                    Ok(Action::Send(frame)) => {
                        if let Some((width, height)) = size {
                            self.set_viewport(width, height);
                        }
                        Some(Step::Send(frame))
                    }
                    Ok(Action::Quit) => Some(Step::Quit),
                    Err(error) => {
                        self.keys.prompt.status = Some(error.to_string());
                        None
                    }
                }
            }
        }
    }

    fn set_viewport(&mut self, width: u16, height: u16) {
        let viewport = Rect::new(0, 0, width, height);
        let (old_width, _) = render::chat_dimensions(self.viewport);
        let (new_width, _) = render::chat_dimensions(viewport);
        if self.chat_offset > 0 && old_width > 0 && new_width > 0 && old_width != new_width {
            let mut old_rows_after = self.chat_offset;
            let mut new_rows_after: usize = 0;
            for line in present::chat_lines(&self.session).iter().rev() {
                let old_rows = render::wrap_chat_line(line, old_width).len();
                let new_rows = render::wrap_chat_line(line, new_width).len();
                if old_rows_after < old_rows {
                    // The bottom row stays in the same message. If that
                    // message has fewer rows now, use its first available row.
                    self.chat_offset = new_rows_after
                        .saturating_add(old_rows_after.min(new_rows.saturating_sub(1)));
                    break;
                }
                old_rows_after -= old_rows;
                new_rows_after = new_rows_after.saturating_add(new_rows);
            }
        }
        self.viewport = viewport;
        self.clamp_chat_offset();
    }

    fn clamp_chat_offset(&mut self) {
        if self.chat_offset > 0 {
            let (width, rows) = render::chat_dimensions(self.viewport);
            if width > 0 && rows > 0 {
                let visible = present::chat_lines(&self.session)
                    .iter()
                    .map(|line| render::wrap_chat_line(line, width).len())
                    .sum::<usize>();
                self.chat_offset = self.chat_offset.min(visible.saturating_sub(rows));
            }
        }
    }

    fn browse_rooms(&mut self, key: &Key) -> Option<Step> {
        match key {
            Key::Up => self.room_offset = self.room_offset.saturating_sub(1),
            Key::Down => {
                let last = present::selector_lines(&self.session)
                    .len()
                    .saturating_sub(1);
                self.room_offset = self.room_offset.saturating_add(1).min(last);
            }
            Key::Enter | Key::Right => {
                let after = self.session.records()?["next_after"].as_str()?;
                match frames::records(&self.capability, Some(ROOM_PREFIX), Some(after)) {
                    Ok(frame) => return Some(Step::Send(frame)),
                    Err(error) => self.keys.prompt.status = Some(error.to_string()),
                }
            }
            _ => {}
        }
        None
    }

    /// Keep keyboard field traversal aligned with the currently accepted form.
    fn sync_form_field_count(&mut self) {
        let count = form::active(&self.session).map_or(0, |active| active.fields.len());
        self.keys.set_form_field_count(count);
    }

    /// Whether Enter answers the form in force: the chat line has
    /// focus, a form is in force, and the typed line is an answer.
    fn answering(&self) -> bool {
        self.keys.prompt.focus == Focus::Chat
            && form::is_answer(&self.keys.prompt.text)
            && form::active(&self.session).is_some()
    }

    fn maybe_trigger_audio_bell(&mut self, frame: &Value) {
        if !self.caps.audio.is_enabled() {
            return;
        }
        let is_notification = frame["type"] == "event"
            && frame["event"]["kind"]["kind"].as_str() == Some("notification");
        let is_audio_surface =
            frame["type"] == "view" && frame["surface"]["kind"].as_str() == Some("audio");
        if is_notification || is_audio_surface {
            self.pending_bell = true;
        }
    }

    fn sync_semantic_table(&mut self) {
        let next = self
            .session
            .view()
            .and_then(|view| view.get("surface"))
            .filter(|surface| !surface.is_null())
            .and_then(|surface| serde_json::from_value::<WorldSurface>(surface.clone()).ok())
            .and_then(|surface| match surface {
                WorldSurface::Semantic(sem) => SemanticTableView::from_semantic(&sem),
                _ => None,
            });
        match (&mut self.table_view, next) {
            (Some(existing), Some(mut fresh)) => {
                fresh.sort_col = existing.sort_col;
                fresh.sort_asc = existing.sort_asc;
                fresh.filter_query.clone_from(&existing.filter_query);
                fresh.search_query.clone_from(&existing.search_query);
                *existing = fresh;
            }
            (slot, other) => {
                *slot = other;
                if slot.is_none() {
                    self.table_filter_input = false;
                }
            }
        }
    }

    fn handle_table_key(&mut self, key: &Key) -> bool {
        let Some(table) = self.table_view.as_mut() else {
            return false;
        };
        if self.table_filter_input {
            match key {
                Key::Enter => {
                    self.table_filter_input = false;
                    self.keys.prompt.status = None;
                    return true;
                }
                Key::Esc => {
                    self.table_filter_input = false;
                    table.filter_query.clear();
                    self.keys.prompt.status = None;
                    return true;
                }
                Key::Backspace => {
                    table.filter_query.pop();
                    self.keys.prompt.status = Some(format!("filter: {}", table.filter_query));
                    return true;
                }
                Key::Char(c) if !c.is_control() => {
                    table.filter_query.push(*c);
                    self.keys.prompt.status = Some(format!("filter: {}", table.filter_query));
                    return true;
                }
                _ => return false,
            }
        }
        match key {
            Key::Char('s') => {
                table.cycle_sort();
                true
            }
            Key::Char('/') => {
                self.table_filter_input = true;
                self.keys.prompt.status = Some(format!("filter: {}", table.filter_query));
                true
            }
            _ => false,
        }
    }

    fn handle_mouse(&mut self, mouse: ShellMouse) {
        match mouse {
            ShellMouse::Down { col, row } => {
                if let Some(target) = render::panel_at(self.viewport, self.keys.focus(), col, row) {
                    self.keys.set_focus(target);
                }
            }
            ShellMouse::ScrollUp { col, row } => {
                let target = render::panel_at(self.viewport, self.keys.focus(), col, row)
                    .unwrap_or_else(|| self.keys.focus());
                match target {
                    Focus::Selector => {
                        self.room_offset = self.room_offset.saturating_sub(1);
                    }
                    Focus::Chat | Focus::Document | Focus::FormField(_) => {
                        self.chat_offset = self.chat_offset.saturating_add(1);
                        self.clamp_chat_offset();
                    }
                }
            }
            ShellMouse::ScrollDown { col, row } => {
                let target = render::panel_at(self.viewport, self.keys.focus(), col, row)
                    .unwrap_or_else(|| self.keys.focus());
                match target {
                    Focus::Selector => {
                        let last = present::selector_lines(&self.session)
                            .len()
                            .saturating_sub(1);
                        self.room_offset = self.room_offset.saturating_add(1).min(last);
                    }
                    Focus::Chat | Focus::Document | Focus::FormField(_) => {
                        self.chat_offset = self.chat_offset.saturating_sub(1);
                        self.clamp_chat_offset();
                    }
                }
            }
        }
    }

    /// Show a status line in the input line's title, such as a failed
    /// redial.
    pub fn set_status(&mut self, status: Option<String>) {
        self.keys.prompt.status = status;
    }

    /// The three panels for the current fold.
    #[must_use]
    pub fn panels(&self) -> Panels {
        present::project_with_caps(&self.session, self.caps.unicode, self.table_view.as_ref())
    }

    /// Draw the panels and the input line.
    pub fn draw(&self, frame: &mut Frame<'_>) {
        let mut panels = self.panels();
        let last = panels.selector.len().saturating_sub(1);
        panels.selector.drain(..self.room_offset.min(last));
        render::draw_with_options(
            frame,
            &panels,
            &self.keys.prompt,
            self.chat_offset,
            self.caps.unicode,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_is_terminal_distinguishes_continuing_and_ending_steps() {
        assert!(!Step::Send(serde_json::json!({})).is_terminal());
        assert!(!Step::Reconnect.is_terminal());
        assert!(Step::Quit.is_terminal());
        assert!(Step::End("refused".to_owned()).is_terminal());
    }

    #[test]
    fn app_state_queries_track_initial_join_and_reconnect_state() {
        let mut app = App::new("cap-demo");
        assert!(!app.is_joined());
        assert_eq!(app.viewport(), Rect::new(0, 0, 80, 24));
        assert_eq!(app.room_offset(), 0);
        assert_eq!(app.chat_offset(), 0);
        assert!(!app.is_reconnecting());

        let frames = app.opening_frames(120, 40).expect("opening frames");
        assert_eq!(frames.len(), 3);
        assert!(app.is_joined());
        assert_eq!(app.viewport(), Rect::new(0, 0, 120, 40));

        let step = app.handle(Input::HostClosed);
        assert_eq!(step, Some(Step::Reconnect));
        assert!(app.is_reconnecting());

        app.set_status(None);
        assert!(!app.is_reconnecting());
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn mouse_click_focuses_panel_and_audio_bell_fires_when_enabled() {
        use crate::term_caps::TerminalProbe;

        let mut app = App::new("cap-demo");
        let caps = TerminalCapabilities::negotiate(
            TerminalProbe {
                ansi: true,
                unicode: false,
                allow_mouse: true,
                allow_bell: true,
                ..TerminalProbe::default()
            },
            &[],
        );
        app.set_capabilities(caps);
        assert_eq!(app.capabilities(), caps);

        // Mouse click in Selector area switches focus from default Chat to Selector.
        assert_eq!(app.keys().focus(), Focus::Chat);
        app.handle(Input::Mouse(ShellMouse::Down { col: 2, row: 2 }));
        assert_eq!(app.keys().focus(), Focus::Selector);

        // Mouse click in Document area switches focus to Document.
        app.handle(Input::Mouse(ShellMouse::Down { col: 40, row: 2 }));
        assert_eq!(app.keys().focus(), Focus::Document);

        // Seed a valid snapshot so subsequent event and view frames fold cleanly.
        app.handle(Input::Host(serde_json::json!({
            "type": "snapshot",
            "snapshot": {
                "world_id": "lobby",
                "current_sequence": 0,
                "participants": [{ "id": 1, "display_name": "ann" }],
                "events": []
            }
        })));

        // Notification event triggers pending bell when AudioHook is enabled.
        app.handle(Input::Host(serde_json::json!({
            "type": "event",
            "event": {
                "sequence": 1,
                "participant_id": 0,
                "kind": { "kind": "notification", "data": { "text": "ping" } }
            }
        })));
        assert!(app.take_pending_bell());
        assert!(!app.take_pending_bell());

        // AudioSurface view triggers pending bell when AudioHook is enabled.
        app.handle(Input::Host(serde_json::json!({
            "type": "view",
            "sequence": 1,
            "data": "audio",
            "view_revision": 1,
            "resume_token": "r1",
            "surface": {
                "kind": "audio",
                "version": 1,
                "cues": [{ "id": "beep", "label": "Beep", "tone_hz": 440, "duration_ms": 100 }]
            }
        })));
        assert!(app.take_pending_bell());
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn app_handles_semantic_table_sort_and_filter_keys_in_document_focus() {
        let mut app = App::new("cap-demo");
        app.handle(Input::Host(serde_json::json!({
            "type": "snapshot",
            "snapshot": {
                "world_id": "lobby",
                "current_sequence": 1,
                "participants": [],
                "events": []
            }
        })));
        app.handle(Input::Host(serde_json::json!({
            "type": "view",
            "sequence": 1,
            "data": "table",
            "view_revision": 1,
            "resume_token": "r1",
            "surface": {
                "kind": "semantic",
                "version": 1,
                "title": "Scores",
                "root": {
                    "kind": "page",
                    "children": [{
                        "kind": "table",
                        "children": [
                            { "kind": "row", "children": [
                                { "kind": "cell", "attrs": { "kind": "header" }, "text": "Name" },
                                { "kind": "cell", "attrs": { "kind": "header" }, "text": "Pts" }
                            ]},
                            { "kind": "row", "children": [
                                { "kind": "cell", "text": "Zed" },
                                { "kind": "cell", "text": "10" }
                            ]},
                            { "kind": "row", "children": [
                                { "kind": "cell", "text": "Amy" },
                                { "kind": "cell", "text": "99" }
                            ]}
                        ]
                    }]
                },
                "actions": []
            }
        })));
        assert!(app.table_view().is_some());

        // Focus Document, press 's' to sort ascending by Name (Amy first).
        app.handle(Input::Mouse(ShellMouse::Down { col: 40, row: 2 }));
        assert_eq!(app.keys().focus(), Focus::Document);
        assert_eq!(app.handle(Input::Key(Key::Char('s'))), None);
        assert_eq!(app.table_view().unwrap().visible_rows()[0][0], "Amy");

        // Press '/' then 'z' then Enter to filter to Zed only.
        assert_eq!(app.handle(Input::Key(Key::Char('/'))), None);
        assert_eq!(app.handle(Input::Key(Key::Char('z'))), None);
        assert_eq!(app.handle(Input::Key(Key::Enter)), None);
        assert_eq!(app.table_view().unwrap().visible_rows().len(), 1);
        assert_eq!(app.table_view().unwrap().visible_rows()[0][0], "Zed");
    }
}
