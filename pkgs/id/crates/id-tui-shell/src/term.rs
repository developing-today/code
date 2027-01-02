//! Crossterm events onto the shell's backend-independent [`Key`]s
//! (#12818).
//!
//! Only key presses count: release and repeat events from terminals
//! that report them are ignored, so a key is never sent twice. Control
//! combinations other than the ones the shell binds are dropped rather
//! than typed.

use ratatui::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent, MouseEventKind,
};

use crate::keys::Key;

/// Backend-independent mouse action translated from crossterm SGR 1006 events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellMouse {
    /// Mouse button pressed at `(col, row)`.
    Down {
        /// Zero-based column coordinate.
        col: u16,
        /// Zero-based row coordinate.
        row: u16,
    },
    /// Scroll wheel moved up at `(col, row)`.
    ScrollUp {
        /// Zero-based column coordinate.
        col: u16,
        /// Zero-based row coordinate.
        row: u16,
    },
    /// Scroll wheel moved down at `(col, row)`.
    ScrollDown {
        /// Zero-based column coordinate.
        col: u16,
        /// Zero-based row coordinate.
        row: u16,
    },
}

/// Minimum clamped terminal width reported to the shell.
pub const MIN_RESIZE_COLS: u16 = 1;
/// Maximum clamped terminal width reported to the shell.
pub const MAX_RESIZE_COLS: u16 = 500;
/// Minimum clamped terminal height reported to the shell.
pub const MIN_RESIZE_ROWS: u16 = 1;
/// Maximum clamped terminal height reported to the shell.
pub const MAX_RESIZE_ROWS: u16 = 200;

/// Clamp raw terminal resize dimensions to the shell's supported bounds,
/// matching `App::opening_frames` even when a minimized window reports zero.
#[must_use]
pub const fn clamp_resize(width: u16, height: u16) -> (u16, u16) {
    let clamped_w = if width < MIN_RESIZE_COLS {
        MIN_RESIZE_COLS
    } else if width > MAX_RESIZE_COLS {
        MAX_RESIZE_COLS
    } else {
        width
    };
    let clamped_h = if height < MIN_RESIZE_ROWS {
        MIN_RESIZE_ROWS
    } else if height > MAX_RESIZE_ROWS {
        MAX_RESIZE_ROWS
    } else {
        height
    };
    (clamped_w, clamped_h)
}

/// The shell key for one terminal event, if it is one the shell uses.
#[must_use]
pub fn key(event: &Event) -> Option<Key> {
    match event {
        Event::Key(key) => key_press(key),
        Event::Paste(text) => Some(Key::Paste(text.clone())),
        // Use the same bounds as App::opening_frames, including a
        // temporarily zero-sized terminal while the window is minimized.
        Event::Resize(width, height) => {
            let (w, h) = clamp_resize(*width, *height);
            Some(Key::Resize(w, h))
        }
        _ => None,
    }
}

/// The shell mouse action for one terminal event, if it is a click or scroll.
#[must_use]
pub const fn mouse(event: &Event) -> Option<ShellMouse> {
    let Event::Mouse(MouseEvent {
        kind, column, row, ..
    }) = event
    else {
        return None;
    };
    match kind {
        MouseEventKind::Down(_) => Some(ShellMouse::Down {
            col: *column,
            row: *row,
        }),
        MouseEventKind::ScrollUp => Some(ShellMouse::ScrollUp {
            col: *column,
            row: *row,
        }),
        MouseEventKind::ScrollDown => Some(ShellMouse::ScrollDown {
            col: *column,
            row: *row,
        }),
        _ => None,
    }
}

fn key_press(key: &KeyEvent) -> Option<Key> {
    if key.kind != KeyEventKind::Press {
        return None;
    }
    let control = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Char('c') if control => Some(Key::CtrlC),
        KeyCode::Char('r') if control => Some(Key::CtrlR),
        KeyCode::Char('g') if key.modifiers == KeyModifiers::CONTROL => Some(Key::CtrlG),
        KeyCode::Char(_) if control => None,
        KeyCode::Char(c) => Some(Key::Char(c)),
        KeyCode::Up if key.modifiers.is_empty() => Some(Key::Up),
        KeyCode::Down if key.modifiers.is_empty() => Some(Key::Down),
        KeyCode::Left if key.modifiers.is_empty() => Some(Key::Left),
        KeyCode::Right if key.modifiers.is_empty() => Some(Key::Right),
        KeyCode::Enter => Some(Key::Enter),
        KeyCode::Backspace => Some(Key::Backspace),
        KeyCode::Tab => Some(Key::Tab),
        KeyCode::BackTab => Some(Key::BackTab),
        KeyCode::Esc => Some(Key::Esc),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode, modifiers: KeyModifiers) -> Event {
        Event::Key(KeyEvent::new_with_kind(
            code,
            modifiers,
            KeyEventKind::Press,
        ))
    }

    #[test]
    fn clamp_resize_bounds_zero_and_oversized_dimensions() {
        assert_eq!(clamp_resize(0, 0), (MIN_RESIZE_COLS, MIN_RESIZE_ROWS));
        assert_eq!(clamp_resize(80, 24), (80, 24));
        assert_eq!(clamp_resize(999, 999), (MAX_RESIZE_COLS, MAX_RESIZE_ROWS));
        assert_eq!(key(&Event::Resize(0, 500)), Some(Key::Resize(1, 200)));
    }

    #[test]
    fn key_translates_bound_controls_and_drops_unbound_or_non_press() {
        assert_eq!(
            key(&press(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(Key::CtrlC)
        );
        assert_eq!(
            key(&press(KeyCode::Char('r'), KeyModifiers::CONTROL)),
            Some(Key::CtrlR)
        );
        assert_eq!(
            key(&press(KeyCode::Char('g'), KeyModifiers::CONTROL)),
            Some(Key::CtrlG)
        );
        assert_eq!(
            key(&press(
                KeyCode::Char('g'),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT
            )),
            None
        );
        assert_eq!(key(&press(KeyCode::Char('x'), KeyModifiers::CONTROL)), None);
        assert_eq!(
            key(&press(KeyCode::Char('a'), KeyModifiers::NONE)),
            Some(Key::Char('a'))
        );

        let release = Event::Key(KeyEvent::new_with_kind(
            KeyCode::Char('a'),
            KeyModifiers::NONE,
            KeyEventKind::Release,
        ));
        assert_eq!(key(&release), None);
    }

    #[test]
    fn key_translates_navigation_paste_and_ignores_modified_arrows() {
        assert_eq!(key(&press(KeyCode::Up, KeyModifiers::NONE)), Some(Key::Up));
        assert_eq!(key(&press(KeyCode::Up, KeyModifiers::SHIFT)), None);
        assert_eq!(
            key(&press(KeyCode::Enter, KeyModifiers::NONE)),
            Some(Key::Enter)
        );
        assert_eq!(
            key(&press(KeyCode::BackTab, KeyModifiers::SHIFT)),
            Some(Key::BackTab)
        );
        assert_eq!(
            key(&Event::Paste("hello".to_owned())),
            Some(Key::Paste("hello".to_owned()))
        );
    }

    #[test]
    fn mouse_translates_down_and_scroll_events() {
        use ratatui::crossterm::event::MouseButton;

        let click = Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 12,
            row: 5,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(mouse(&click), Some(ShellMouse::Down { col: 12, row: 5 }));

        let up = Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: 40,
            row: 18,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(mouse(&up), Some(ShellMouse::ScrollUp { col: 40, row: 18 }));

        let down = Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 40,
            row: 18,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(
            mouse(&down),
            Some(ShellMouse::ScrollDown { col: 40, row: 18 })
        );

        let moved = Event::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: 1,
            row: 1,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(mouse(&moved), None);
    }
}
