//! Cross-platform TUI shell capability statement, key classification, focus
//! cycling, and chat paste normalization regression tests.

use id_tui_shell::keys::{Action, Key, Keys, ROOM_PREFIX};
use id_tui_shell::render::{
    CHAT_TITLE, DOCUMENT_TITLE, Focus, INPUT_TITLE, PROMPT, SELECTOR_TITLE,
};
use id_tui_shell::{
    CAPABILITY_STATEMENT_JSON, CONTRACT_NAME, CONTRACT_VERSION, capability_statement,
};

#[test]
fn capability_statement_and_panel_constants_are_valid() {
    assert_eq!(CONTRACT_NAME, "id-shell");
    assert_eq!(CONTRACT_VERSION, 1);
    assert_eq!(ROOM_PREFIX, "room/");
    assert!(!CAPABILITY_STATEMENT_JSON.is_empty());

    let parsed = capability_statement();
    assert!(parsed.is_ok());
    if let Ok(val) = parsed {
        assert!(val.is_object());
    }

    assert!(!SELECTOR_TITLE.is_empty());
    assert!(!DOCUMENT_TITLE.is_empty());
    assert!(!CHAT_TITLE.is_empty());
    assert!(!INPUT_TITLE.is_empty());
    assert!(!PROMPT.is_empty());
}

#[test]
fn key_and_focus_helpers_classify_quit_navigation_and_clamping() {
    assert!(Key::Esc.is_quit());
    assert!(Key::CtrlC.is_quit());
    assert!(!Key::Enter.is_quit());

    assert!(Key::Tab.is_navigation());
    assert!(Key::BackTab.is_navigation());
    assert!(Key::Up.is_navigation());
    assert!(Key::Down.is_navigation());
    assert!(Key::Left.is_navigation());
    assert!(Key::Right.is_navigation());
    assert!(!Key::Char('a').is_navigation());

    assert!(!Focus::Chat.is_form_field());
    assert_eq!(Focus::Chat.form_field_index(), None);
    assert!(Focus::FormField(2).is_form_field());
    assert_eq!(Focus::FormField(2).form_field_index(), Some(2));

    let mut keys = Keys::new("cap:room-test");
    assert_eq!(keys.focus(), Focus::Chat);
    assert_eq!(keys.form_field_count(), 0);

    // Setting FormField focus with zero form fields clamps to Document.
    keys.set_focus(Focus::FormField(3));
    assert_eq!(keys.focus(), Focus::Document);
}

#[test]
fn tab_cycles_panels_and_chat_paste_normalizes_line_breaks() {
    let mut keys = Keys::new("cap:room-test");

    assert_eq!(keys.handle(Key::Tab), Ok(Action::Redraw));
    assert_eq!(keys.focus(), Focus::Selector);
    assert_eq!(keys.handle(Key::Tab), Ok(Action::Redraw));
    assert_eq!(keys.focus(), Focus::Document);
    assert_eq!(keys.handle(Key::Tab), Ok(Action::Redraw));
    assert_eq!(keys.focus(), Focus::Chat);
    assert_eq!(keys.handle(Key::BackTab), Ok(Action::Redraw));
    assert_eq!(keys.focus(), Focus::Document);
    assert_eq!(keys.handle(Key::Tab), Ok(Action::Redraw));
    assert_eq!(keys.focus(), Focus::Chat);

    assert!(!keys.has_draft_text());
    let paste_res = keys.handle(Key::Paste(String::from("hello\nworld\tfrom\r\ntui")));
    assert_eq!(paste_res, Ok(Action::Redraw));
    assert!(keys.has_draft_text());
    assert_eq!(keys.prompt.text, "hello world from tui");

    keys.clear_draft();
    assert!(!keys.has_draft_text());

    let resize_res = keys.handle(Key::Resize(100, 30));
    assert!(matches!(resize_res, Ok(Action::Send(_))));
    assert_eq!(keys.handle(Key::Esc), Ok(Action::Quit));
}
