//! Integration tests for [`Keys`] focus cycling, draft editing, and
//! contract-checked outbound frame emission (#12818).

use id_tui_shell::keys::{Action, Key, Keys, ROOM_PREFIX};
use id_tui_shell::render::Focus;

#[test]
fn key_classifiers_match_quit_and_navigation_sets() {
    assert!(Key::Esc.is_quit());
    assert!(Key::CtrlC.is_quit());
    assert!(!Key::Enter.is_quit());
    assert!(!Key::Char('q').is_quit());

    assert!(Key::Tab.is_navigation());
    assert!(Key::BackTab.is_navigation());
    assert!(Key::Up.is_navigation());
    assert!(Key::Down.is_navigation());
    assert!(Key::Left.is_navigation());
    assert!(Key::Right.is_navigation());
    assert!(!Key::CtrlR.is_navigation());
    assert!(!Key::CtrlG.is_navigation());
}

#[test]
fn tab_backtab_and_set_focus_clamp_when_no_form_fields() {
    let mut keys = Keys::new("cap-demo-1545z");
    assert_eq!(keys.focus(), Focus::Chat);
    assert_eq!(keys.form_field_count(), 0);

    // Tab: Chat -> Selector -> Document -> Chat
    assert_eq!(keys.handle(Key::Tab), Ok(Action::Redraw));
    assert_eq!(keys.focus(), Focus::Selector);
    assert_eq!(keys.handle(Key::Tab), Ok(Action::Redraw));
    assert_eq!(keys.focus(), Focus::Document);
    assert_eq!(keys.handle(Key::Tab), Ok(Action::Redraw));
    assert_eq!(keys.focus(), Focus::Chat);

    // BackTab: Chat -> Document -> Selector -> Chat
    assert_eq!(keys.handle(Key::BackTab), Ok(Action::Redraw));
    assert_eq!(keys.focus(), Focus::Document);
    assert_eq!(keys.handle(Key::BackTab), Ok(Action::Redraw));
    assert_eq!(keys.focus(), Focus::Selector);
    assert_eq!(keys.handle(Key::BackTab), Ok(Action::Redraw));
    assert_eq!(keys.focus(), Focus::Chat);

    // Explicitly focusing FormField when form_field_count == 0 falls back to Document.
    keys.set_focus(Focus::FormField(2));
    assert_eq!(keys.focus(), Focus::Document);
}

#[test]
fn chat_editing_paste_normalization_and_enter_submission() {
    let mut keys = Keys::new("cap-demo-1545z");
    assert!(!keys.has_draft_text());

    assert_eq!(keys.handle(Key::Char('h')), Ok(Action::Redraw));
    assert_eq!(keys.handle(Key::Char('i')), Ok(Action::Redraw));
    assert!(keys.has_draft_text());

    // Paste with embedded newlines/tabs collapses line breaks into single spaces.
    assert_eq!(
        keys.handle(Key::Paste("\nworld\r\t!".to_owned())),
        Ok(Action::Redraw)
    );
    assert_eq!(keys.prompt.text, "hi world !");

    // Backspace removes the last grapheme cluster.
    assert_eq!(keys.handle(Key::Backspace), Ok(Action::Redraw));
    assert_eq!(keys.prompt.text, "hi world ");

    // Enter sends a chat frame and clears the draft.
    let result = keys.handle(Key::Enter);
    assert!(matches!(
        &result,
        Ok(Action::Send(frame)) if frame["type"] == "chat" && frame["text"] == "hi world"
    ));
    assert!(!keys.has_draft_text());
    assert!(keys.prompt.text.is_empty());

    // Enter on an empty/whitespace draft only redraws.
    assert_eq!(keys.handle(Key::Char(' ')), Ok(Action::Redraw));
    assert!(!keys.has_draft_text());
    assert_eq!(keys.handle(Key::Enter), Ok(Action::Redraw));
    keys.clear_draft();
    assert!(keys.prompt.text.is_empty());
}

#[test]
fn global_keys_emit_quit_records_and_resize_frames() {
    let mut keys = Keys::new("cap-room-token");

    assert_eq!(keys.handle(Key::Esc), Ok(Action::Quit));
    assert_eq!(keys.handle(Key::CtrlC), Ok(Action::Quit));

    let records_res = keys.handle(Key::CtrlR);
    assert!(matches!(
        &records_res,
        Ok(Action::Send(frame))
            if frame["type"] == "records"
                && frame["prefix"] == ROOM_PREFIX
                && frame["capability"] == "cap-room-token"
    ));

    let resize_res = keys.handle(Key::Resize(120, 40));
    assert!(matches!(
        &resize_res,
        Ok(Action::Send(frame))
            if frame["type"] == "resize"
                && frame["width"] == 120
                && frame["height"] == 40
    ));
}
