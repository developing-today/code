#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_tui_shell::keys::{Action, Key, Keys, ROOM_PREFIX};
use id_tui_shell::render::Focus;

#[test]
fn key_classification_and_quit_actions() {
    assert!(Key::Esc.is_quit());
    assert!(Key::CtrlC.is_quit());
    assert!(!Key::Enter.is_quit());

    for nav in [
        Key::Tab,
        Key::BackTab,
        Key::Up,
        Key::Down,
        Key::Left,
        Key::Right,
    ] {
        assert!(nav.is_navigation());
    }
    assert!(!Key::Char('a').is_navigation());

    let mut keys = Keys::new("cap-1028z");
    assert_eq!(keys.handle(Key::Esc).unwrap(), Action::Quit);
    assert_eq!(keys.handle(Key::CtrlC).unwrap(), Action::Quit);
}

#[test]
fn focus_cycling_clamping_and_ctrl_r_room_records_frame() {
    let mut keys = Keys::new("cap-1028z");
    assert_eq!(keys.form_field_count(), 0);
    assert!(!keys.has_draft_text());

    // Setting FormField focus with 0 form fields clamps to Document.
    keys.set_focus(Focus::FormField(3));
    assert_eq!(keys.focus(), Focus::Document);

    // Tab advances Document -> Chat -> Selector -> Document.
    assert_eq!(keys.handle(Key::Tab).unwrap(), Action::Redraw);
    assert_eq!(keys.focus(), Focus::Chat);
    assert_eq!(keys.handle(Key::Tab).unwrap(), Action::Redraw);
    assert_eq!(keys.focus(), Focus::Selector);
    assert_eq!(keys.handle(Key::BackTab).unwrap(), Action::Redraw);
    assert_eq!(keys.focus(), Focus::Chat);

    // Ctrl-R emits a contract-checked records frame for ROOM_PREFIX.
    let action = keys.handle(Key::CtrlR).unwrap();
    let Action::Send(frame) = action else {
        panic!("expected Action::Send for Ctrl-R, got {action:?}");
    };
    assert_eq!(frame["type"], "records");
    assert_eq!(frame["prefix"], ROOM_PREFIX);

    // Resize emits a contract-checked resize frame.
    let resize_action = keys.handle(Key::Resize(100, 40)).unwrap();
    let Action::Send(resize_frame) = resize_action else {
        panic!("expected Action::Send for Resize, got {resize_action:?}");
    };
    assert_eq!(resize_frame["type"], "resize");
    assert_eq!(resize_frame["width"], 100);
    assert_eq!(resize_frame["height"], 40);
}
