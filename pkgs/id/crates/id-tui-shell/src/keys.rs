//! Key handling for the TUI shell (#12818): terminal keys into the
//! frames the statement sends.
//!
//! [`Keys::handle`] is pure: it takes one [`Key`] and returns what the
//! shell should do, building every outbound frame with
//! [`crate::frames`], so each frame is checked against the contract
//! before it can leave. The terminal loop maps its backend's key events
//! onto [`Key`]; nothing here knows about a particular terminal.
//!
//! - **Chat focus:** typing edits the input line, Enter sends it as a
//!   `chat` frame, a paste is inserted into the line.
//! - **Document focus:** keys go to the world as `input` bytes (Enter
//!   is a carriage return, Backspace is DEL), a paste is a `paste`
//!   frame. This is the act surface the world's program reads.
//! - **Anywhere:** Tab and Shift-Tab move focus, Ctrl-R asks for the
//!   room records, a terminal resize sends `resize`, Esc and Ctrl-C
//!   quit.
//!
//! Human shells send no `screen_revision`; that token is for agents.

use serde_json::Value;
use unicode_segmentation::UnicodeSegmentation;

use crate::frames::{self, FrameError};
use crate::render::{Focus, Prompt};

/// The record prefix the room selector lists.
pub const ROOM_PREFIX: &str = "room/";

/// A terminal key, independent of the terminal backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    /// A printable character.
    Char(char),
    /// Enter / Return.
    Enter,
    /// Backspace.
    Backspace,
    /// Tab: focus the next panel.
    Tab,
    /// Shift-Tab: focus the previous panel.
    BackTab,
    /// Escape: quit.
    Esc,
    /// Ctrl-C: quit.
    CtrlC,
    /// Ctrl-R: refresh the room records.
    CtrlR,
    /// Bracketed paste.
    Paste(String),
    /// The terminal was resized to this many columns and rows.
    Resize(u16, u16),
    /// Up arrow key.
    Up,
    /// Down arrow key.
    Down,
    /// Left arrow key.
    Left,
    /// Right arrow key.
    Right,
    /// Ctrl-G: escape from focused child pane input back to shell navigation.
    CtrlG,
}

impl Key {
    /// True when this key requests leaving the session (`Esc` or `Ctrl-C`).
    #[must_use]
    pub const fn is_quit(&self) -> bool {
        matches!(self, Self::Esc | Self::CtrlC)
    }

    /// True when this key moves focus or cursor navigation (`Tab`, `BackTab`, or arrows).
    #[must_use]
    pub const fn is_navigation(&self) -> bool {
        matches!(
            self,
            Self::Tab | Self::BackTab | Self::Up | Self::Down | Self::Left | Self::Right
        )
    }
}

/// What the shell should do after a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Only local state changed; redraw.
    Redraw,
    /// Send this contract-checked frame to the host, then redraw.
    Send(Value),
    /// Leave the session.
    Quit,
}

/// Local input state: the prompt the renderer draws, plus the join
/// capability that `records` requests carry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    /// What the input line shows and where focus is.
    pub prompt: Prompt,
    capability: String,
    form_field_count: usize,
}

const fn next(focus: Focus, form_field_count: usize) -> Focus {
    match focus {
        Focus::Selector => Focus::Document,
        Focus::Document if form_field_count > 0 => Focus::FormField(0),
        Focus::Document => Focus::Chat,
        Focus::FormField(index) if index + 1 < form_field_count => Focus::FormField(index + 1),
        Focus::FormField(_) => Focus::Chat,
        Focus::Chat => Focus::Selector,
    }
}

const fn previous(focus: Focus, form_field_count: usize) -> Focus {
    match focus {
        Focus::Selector => Focus::Chat,
        Focus::Document => Focus::Selector,
        Focus::FormField(0) => Focus::Document,
        Focus::FormField(index) => Focus::FormField(index - 1),
        Focus::Chat if form_field_count > 0 => Focus::FormField(form_field_count - 1),
        Focus::Chat => Focus::Document,
    }
}

impl Keys {
    /// Input state for a session joined with `capability`, focused on
    /// the chat.
    #[must_use]
    pub fn new(capability: &str) -> Self {
        Self {
            prompt: Prompt::default(),
            capability: capability.to_owned(),
            form_field_count: 0,
        }
    }

    /// Current focused panel or form field.
    #[must_use]
    pub const fn focus(&self) -> Focus {
        self.prompt.focus
    }

    /// Number of navigable fields in the currently presented form.
    #[must_use]
    pub const fn form_field_count(&self) -> usize {
        self.form_field_count
    }

    /// Move focus explicitly, clamping [`Focus::FormField`] indices to the
    /// active form's field count (or falling back to [`Focus::Document`] when
    /// no form fields exist).
    pub const fn set_focus(&mut self, focus: Focus) {
        self.prompt.focus = match focus {
            Focus::FormField(_) if self.form_field_count == 0 => Focus::Document,
            Focus::FormField(index) if index >= self.form_field_count => {
                Focus::FormField(self.form_field_count - 1)
            }
            other => other,
        };
    }

    /// True when the local chat input buffer contains non-whitespace text ready to send.
    #[must_use]
    pub fn has_draft_text(&self) -> bool {
        !self.prompt.text.trim().is_empty()
    }

    /// Clear any unsent text in the local chat input buffer.
    pub fn clear_draft(&mut self) {
        self.prompt.text.clear();
    }

    /// Update the form's navigable field count, clamping stale focus after a
    /// host replaces or closes the presented form.
    pub(crate) fn set_form_field_count(&mut self, count: usize) {
        self.form_field_count = count;
        if let Focus::FormField(index) = self.prompt.focus {
            self.prompt.focus = if count == 0 {
                Focus::Document
            } else if index >= count {
                Focus::FormField(count - 1)
            } else {
                Focus::FormField(index)
            };
        }
    }

    /// Handle one key.
    ///
    /// # Errors
    ///
    /// The [`FrameError`] of a frame the contract refuses, such as an
    /// oversize paste. The typed text is kept, so nothing is lost.
    pub fn handle(&mut self, key: Key) -> Result<Action, FrameError> {
        match key {
            Key::Esc | Key::CtrlC => return Ok(Action::Quit),
            Key::Tab => {
                self.prompt.focus = next(self.prompt.focus, self.form_field_count);
                return Ok(Action::Redraw);
            }
            Key::BackTab => {
                self.prompt.focus = previous(self.prompt.focus, self.form_field_count);
                return Ok(Action::Redraw);
            }
            Key::CtrlR => {
                return frames::records(&self.capability, Some(ROOM_PREFIX), None)
                    .map(Action::Send);
            }
            Key::Resize(width, height) => {
                return frames::resize(width, height).map(Action::Send);
            }
            _ => {}
        }
        match self.prompt.focus {
            Focus::Chat => self.chat_key(key),
            Focus::Document => Self::document_key(&key),
            Focus::Selector | Focus::FormField(_) => Ok(Action::Redraw),
        }
    }

    fn chat_key(&mut self, key: Key) -> Result<Action, FrameError> {
        match key {
            Key::Char(c) => self.prompt.text.push(c),
            Key::Paste(text) => {
                for c in text.chars() {
                    // Explicit line boundaries must become word separators in chat.
                    if matches!(
                        c,
                        '\r' | '\n'
                            | '\t'
                            | '\u{000b}'
                            | '\u{000c}'
                            | '\u{0085}'
                            | '\u{2028}'
                            | '\u{2029}'
                    ) {
                        if self
                            .prompt
                            .text
                            .chars()
                            .next_back()
                            .is_some_and(|last| !last.is_whitespace())
                        {
                            self.prompt.text.push(' ');
                        }
                    } else if !c.is_control() {
                        self.prompt.text.push(c);
                    }
                }
            }
            Key::Backspace => {
                if let Some((start, _)) = self.prompt.text.grapheme_indices(true).next_back() {
                    self.prompt.text.truncate(start);
                }
            }
            Key::Enter => {
                let text = self.prompt.text.trim();
                if text.is_empty() {
                    return Ok(Action::Redraw);
                }
                let frame = frames::chat(text, None)?;
                self.prompt.text.clear();
                return Ok(Action::Send(frame));
            }
            _ => {}
        }
        Ok(Action::Redraw)
    }

    fn document_key(key: &Key) -> Result<Action, FrameError> {
        let mut buf = [0_u8; 4];
        let bytes: &[u8] = match key {
            Key::Char(c) => c.encode_utf8(&mut buf).as_bytes(),
            Key::Enter => b"\r",
            Key::Backspace => b"\x7f",
            Key::Up => b"\x1b[A",
            Key::Down => b"\x1b[B",
            Key::Left => b"\x1b[D",
            Key::Right => b"\x1b[C",
            Key::Paste(text) => return frames::paste(text, None).map(Action::Send),
            _ => return Ok(Action::Redraw),
        };
        frames::input(bytes, None).map(Action::Send)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn key_predicates_classify_quit_and_navigation() {
        assert!(Key::Esc.is_quit());
        assert!(Key::CtrlC.is_quit());
        assert!(!Key::Tab.is_quit());

        assert!(Key::Tab.is_navigation());
        assert!(Key::BackTab.is_navigation());
        assert!(Key::Up.is_navigation());
        assert!(Key::Down.is_navigation());
        assert!(Key::Left.is_navigation());
        assert!(Key::Right.is_navigation());
        assert!(!Key::Enter.is_navigation());
        assert!(!Key::Char('a').is_navigation());
    }

    #[test]
    fn set_focus_clamps_out_of_range_form_fields() {
        let mut keys = Keys::new("cap-token");
        assert_eq!(keys.form_field_count(), 0);
        keys.set_focus(Focus::FormField(2));
        assert_eq!(keys.focus(), Focus::Document);

        keys.set_form_field_count(2);
        assert_eq!(keys.form_field_count(), 2);
        keys.set_focus(Focus::FormField(9));
        assert_eq!(keys.focus(), Focus::FormField(1));
        keys.set_focus(Focus::FormField(0));
        assert_eq!(keys.focus(), Focus::FormField(0));
    }

    #[test]
    fn draft_helpers_reflect_trimmed_text_and_clear_buffer() {
        let mut keys = Keys::new("cap-token");
        keys.set_focus(Focus::Chat);
        assert!(!keys.has_draft_text());

        keys.handle(Key::Paste("   \n\t ".to_owned())).unwrap();
        assert!(!keys.has_draft_text());
        // Production paste keeps spaces verbatim (only line boundaries
        // collapse, and only after non-whitespace); the whitespace residue
        // is not draft text, and clear_draft empties the buffer.
        keys.clear_draft();

        keys.handle(Key::Paste("hello\nworld".to_owned())).unwrap();
        assert!(keys.has_draft_text());
        assert_eq!(keys.prompt.text, "hello world");

        keys.clear_draft();
        assert!(!keys.has_draft_text());
        assert!(keys.prompt.text.is_empty());
    }

    #[test]
    fn document_focus_encodes_arrows_and_backspace() {
        let mut keys = Keys::new("cap-token");
        keys.set_focus(Focus::Document);
        let up = keys.handle(Key::Up).unwrap();
        assert!(matches!(up, Action::Send(_)));
        let bs = keys.handle(Key::Backspace).unwrap();
        assert!(matches!(bs, Action::Send(_)));
    }
}
