//! Regression tests for TUI shell key handling, focus cycling, and
//! F13.1 contract frame bounds in `id-tui-shell` (#12818).

use std::error::Error;

use id_tui_shell::frames::{
    self, MAX_CAPABILITY_BYTES, MAX_PASTE_BYTES, MAX_RESUME_TOKEN_BYTES,
};
use id_tui_shell::keys::{Action, Key, Keys, ROOM_PREFIX};
use id_tui_shell::render::Focus;

#[test]
fn tab_and_backtab_cycle_focus_across_panels_without_form_fields() -> Result<(), Box<dyn Error>> {
    let mut keys = Keys::new("cap-tui-test");
    assert_eq!(keys.focus(), Focus::Chat);

    assert_eq!(keys.handle(Key::Tab)?, Action::Redraw);
    assert_eq!(keys.focus(), Focus::Selector);

    assert_eq!(keys.handle(Key::Tab)?, Action::Redraw);
    assert_eq!(keys.focus(), Focus::Document);

    assert_eq!(keys.handle(Key::Tab)?, Action::Redraw);
    assert_eq!(keys.focus(), Focus::Chat);

    assert_eq!(keys.handle(Key::BackTab)?, Action::Redraw);
    assert_eq!(keys.focus(), Focus::Document);

    assert_eq!(keys.handle(Key::BackTab)?, Action::Redraw);
    assert_eq!(keys.focus(), Focus::Selector);

    // Out-of-range FormField falls back to Document when form_field_count == 0.
    keys.set_focus(Focus::FormField(4));
    assert_eq!(keys.focus(), Focus::Document);
    Ok(())
}

#[test]
fn chat_focus_normalizes_pasted_lines_handles_backspace_and_sends_chat()
-> Result<(), Box<dyn Error>> {
    let mut keys = Keys::new("cap-tui-test");
    keys.set_focus(Focus::Chat);

    // Whitespace-only draft does not send a chat frame.
    let _ = keys.handle(Key::Char(' '))?;
    assert!(!keys.has_draft_text());
    assert_eq!(keys.handle(Key::Enter)?, Action::Redraw);
    keys.clear_draft();

    // Multi-line paste collapses explicit line boundaries to a single space and strips control chars.
    let _ = keys.handle(Key::Paste("alpha\r\nbeta\u{2028}gamma\x07!".to_owned()))?;
    assert_eq!(keys.prompt.text, "alpha beta gamma!");
    assert!(keys.has_draft_text());

    // Backspace removes the last grapheme cluster.
    let _ = keys.handle(Key::Backspace)?;
    assert_eq!(keys.prompt.text, "alpha beta gamma");

    let action = keys.handle(Key::Enter)?;
    assert!(keys.prompt.text.is_empty());
    let Action::Send(frame) = action else {
        return Err(format!("expected Action::Send for chat, got {action:?}").into());
    };
    assert_eq!(frame["type"], "chat");
    assert_eq!(frame["text"], "alpha beta gamma");
    Ok(())
}

#[test]
fn document_focus_forwards_input_and_rejects_oversize_paste() -> Result<(), Box<dyn Error>> {
    let mut keys = Keys::new("cap-tui-test");
    keys.set_focus(Focus::Document);

    for key in [
        Key::Char('x'),
        Key::Enter,
        Key::Backspace,
        Key::Up,
        Key::Down,
        Key::Left,
        Key::Right,
    ] {
        let action = keys.handle(key)?;
        let Action::Send(frame) = action else {
            return Err(format!("expected input Action::Send, got {action:?}").into());
        };
        assert_eq!(frame["type"], "input");
    }

    let paste_action = keys.handle(Key::Paste("hello world".to_owned()))?;
    let Action::Send(frame) = paste_action else {
        return Err(format!("expected paste Action::Send, got {paste_action:?}").into());
    };
    assert_eq!(frame["type"], "paste");
    assert_eq!(frame["text"], "hello world");

    let oversize = "p".repeat(MAX_PASTE_BYTES + 1);
    let Err(frame_err) = keys.handle(Key::Paste(oversize)) else {
        return Err("expected OutOfContract error for oversize paste".into());
    };
    assert!(frame_err.is_out_of_contract());
    assert!(!frame_err.is_contract_unavailable());
    Ok(())
}

#[test]
fn global_keys_and_join_frame_bounds_match_contract() -> Result<(), Box<dyn Error>> {
    let mut keys = Keys::new("cap-tui-global");

    let records_action = keys.handle(Key::CtrlR)?;
    let Action::Send(records_frame) = records_action else {
        return Err(format!("expected records Action::Send, got {records_action:?}").into());
    };
    assert_eq!(records_frame["type"], "records");
    assert_eq!(records_frame["prefix"], ROOM_PREFIX);

    let resize_action = keys.handle(Key::Resize(120, 40))?;
    let Action::Send(resize_frame) = resize_action else {
        return Err(format!("expected resize Action::Send, got {resize_action:?}").into());
    };
    assert_eq!(resize_frame["type"], "resize");
    assert_eq!(resize_frame["width"], 120);
    assert_eq!(resize_frame["height"], 40);

    assert_eq!(keys.handle(Key::Esc)?, Action::Quit);
    assert_eq!(keys.handle(Key::CtrlC)?, Action::Quit);

    let oversize_cap = "c".repeat(MAX_CAPABILITY_BYTES + 1);
    assert!(frames::join(&oversize_cap, None, None).is_err_and(|e| e.is_out_of_contract()));

    let oversize_token = "t".repeat(MAX_RESUME_TOKEN_BYTES + 1);
    assert!(
        frames::join("cap-ok", Some(1), Some(&oversize_token))
            .is_err_and(|e| e.is_out_of_contract())
    );
    Ok(())
}
