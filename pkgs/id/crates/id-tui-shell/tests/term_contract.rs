//! ABI.md drift-audit note (2027-01-01): pure Rust host-side contract test.
//! Verifies `id_tui_shell::term::key` translation from crossterm events to
//! `id_tui_shell::keys::Key` only; defines no `wasm32` `web_*` exports,
//! `plaza_*` guest ABI v1 symbols, or `roc_init`/`roc_update`/`roc_view` callbacks.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_tui_shell::keys::Key;
use id_tui_shell::term::key;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

#[test]
fn term_key_translates_resize_paste_and_press_events() {
    assert_eq!(key(&Event::Resize(100, 30)), Some(Key::Resize(100, 30)));
    assert_eq!(
        key(&Event::Paste("clip".to_owned())),
        Some(Key::Paste("clip".to_owned()))
    );

    let enter = Event::Key(KeyEvent::new_with_kind(
        KeyCode::Enter,
        KeyModifiers::NONE,
        KeyEventKind::Press,
    ));
    assert_eq!(key(&enter), Some(Key::Enter));

    let esc = Event::Key(KeyEvent::new_with_kind(
        KeyCode::Esc,
        KeyModifiers::NONE,
        KeyEventKind::Press,
    ));
    assert_eq!(key(&esc), Some(Key::Esc));

    let released = Event::Key(KeyEvent::new_with_kind(
        KeyCode::Char('a'),
        KeyModifiers::NONE,
        KeyEventKind::Release,
    ));
    assert_eq!(key(&released), None);
}
