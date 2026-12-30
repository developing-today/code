#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_tui_shell::keys::{Action, Key, Keys, ROOM_PREFIX};
use id_tui_shell::render::Focus;

#[test]
fn keys_cycles_focus_and_edits_prompt_buffer() {
    assert_eq!(ROOM_PREFIX, "room/");

    let mut keys = Keys::new("cap-1");
    assert_eq!(keys.prompt.focus, Focus::Chat);

    assert_eq!(keys.handle(Key::Tab).unwrap(), Action::Redraw);
    assert_eq!(keys.prompt.focus, Focus::Selector);
    assert_eq!(keys.handle(Key::Tab).unwrap(), Action::Redraw);
    assert_eq!(keys.prompt.focus, Focus::Document);
    assert_eq!(keys.handle(Key::BackTab).unwrap(), Action::Redraw);
    assert_eq!(keys.prompt.focus, Focus::Selector);

    // Character input edits the prompt only under Chat focus; the
    // selector consumes keys as redraws (keys.rs handle focus routing).
    assert_eq!(keys.handle(Key::BackTab).unwrap(), Action::Redraw);
    assert_eq!(keys.prompt.focus, Focus::Chat);

    assert_eq!(keys.handle(Key::Char('h')).unwrap(), Action::Redraw);
    assert_eq!(keys.handle(Key::Char('i')).unwrap(), Action::Redraw);
    assert_eq!(keys.prompt.text, "hi");
    assert_eq!(keys.handle(Key::Backspace).unwrap(), Action::Redraw);
    assert_eq!(keys.prompt.text, "h");

    assert_eq!(keys.handle(Key::Esc).unwrap(), Action::Quit);
    assert_eq!(keys.handle(Key::CtrlC).unwrap(), Action::Quit);
}
