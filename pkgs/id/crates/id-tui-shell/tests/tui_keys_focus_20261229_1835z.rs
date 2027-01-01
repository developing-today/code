//! Contract tests for `id_tui_shell::keys` (focus cycling, chat paste
//! normalization, grapheme backspace, document input/paste/resize/records
//! frames) and `capability_statement()` (`#12818`, `#1071`).

use id_tui_shell::keys::{Action, Key, Keys, ROOM_PREFIX};
use id_tui_shell::render::Focus;
use id_tui_shell::{CONTRACT_NAME, CONTRACT_VERSION, capability_statement};

#[test]
fn capability_statement_parses_and_key_predicates_are_consistent() -> Result<(), String> {
    assert_eq!(CONTRACT_NAME, "id-shell");
    assert_eq!(CONTRACT_VERSION, 1);
    assert_eq!(ROOM_PREFIX, "room/");

    let statement = capability_statement()
        .map_err(|err| format!("capability_statement parse failed: {err}"))?;
    assert!(statement.is_object());

    assert!(Key::Esc.is_quit());
    assert!(Key::CtrlC.is_quit());
    assert!(!Key::CtrlG.is_quit());
    assert!(!Key::CtrlR.is_quit());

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
    assert!(!Key::Enter.is_navigation());
    assert!(!Key::Backspace.is_navigation());
    assert!(!Key::Resize(80, 24).is_navigation());
    Ok(())
}

#[test]
fn tab_and_backtab_cycle_focus_and_set_focus_clamps_without_form() -> Result<(), String> {
    let mut keys = Keys::new("cap-1835z");
    assert_eq!(keys.form_field_count(), 0);
    keys.set_focus(Focus::Chat);
    assert_eq!(keys.focus(), Focus::Chat);

    // Tab: Chat -> Selector -> Document -> Chat.
    assert_eq!(
        keys.handle(Key::Tab).map_err(|err| format!("{err:?}"))?,
        Action::Redraw
    );
    assert_eq!(keys.focus(), Focus::Selector);
    assert_eq!(
        keys.handle(Key::Tab).map_err(|err| format!("{err:?}"))?,
        Action::Redraw
    );
    assert_eq!(keys.focus(), Focus::Document);
    assert_eq!(
        keys.handle(Key::Tab).map_err(|err| format!("{err:?}"))?,
        Action::Redraw
    );
    assert_eq!(keys.focus(), Focus::Chat);

    // BackTab reverses the cycle: Chat -> Document -> Selector -> Chat.
    assert_eq!(
        keys.handle(Key::BackTab)
            .map_err(|err| format!("{err:?}"))?,
        Action::Redraw
    );
    assert_eq!(keys.focus(), Focus::Document);
    assert_eq!(
        keys.handle(Key::BackTab)
            .map_err(|err| format!("{err:?}"))?,
        Action::Redraw
    );
    assert_eq!(keys.focus(), Focus::Selector);

    // FormField focus clamps to Document when form_field_count == 0.
    keys.set_focus(Focus::FormField(3));
    assert_eq!(keys.focus(), Focus::Document);
    Ok(())
}

#[test]
fn chat_focus_normalizes_pasted_lines_supports_backspace_and_emits_chat_frame() -> Result<(), String>
{
    let mut keys = Keys::new("cap-1835z");
    keys.set_focus(Focus::Chat);
    assert!(!keys.has_draft_text());

    // Whitespace-only Enter does not send a frame.
    let _ = keys
        .handle(Key::Char(' '))
        .map_err(|err| format!("{err:?}"))?;
    assert!(!keys.has_draft_text());
    assert_eq!(
        keys.handle(Key::Enter).map_err(|err| format!("{err:?}"))?,
        Action::Redraw
    );
    keys.clear_draft();

    // Paste collapses line breaks into single spaces and strips control chars.
    let _ = keys
        .handle(Key::Paste("hello\nworld\r\t\x07!".to_owned()))
        .map_err(|err| format!("{err:?}"))?;
    assert!(keys.has_draft_text());
    assert_eq!(keys.prompt.text, "hello world !");

    // Backspace removes the trailing grapheme cleanly.
    let _ = keys
        .handle(Key::Backspace)
        .map_err(|err| format!("{err:?}"))?;
    assert_eq!(keys.prompt.text, "hello world ");

    // Enter sends trimmed chat frame and clears the draft buffer.
    let action = keys.handle(Key::Enter).map_err(|err| format!("{err:?}"))?;
    match action {
        Action::Send(frame) => {
            assert_eq!(frame["type"], "chat");
            assert_eq!(frame["text"], "hello world");
        }
        other => return Err(format!("expected Action::Send(chat), got {other:?}")),
    }
    assert!(!keys.has_draft_text());
    assert!(keys.prompt.text.is_empty());
    Ok(())
}

#[test]
fn document_focus_and_global_shortcuts_emit_contract_checked_frames() -> Result<(), String> {
    let mut keys = Keys::new("cap-1835z");
    keys.set_focus(Focus::Document);

    // Printable char, Enter, Backspace, and arrows produce `input` frames.
    for key in [
        Key::Char('x'),
        Key::Enter,
        Key::Backspace,
        Key::Up,
        Key::Down,
        Key::Left,
        Key::Right,
    ] {
        let action = keys.handle(key).map_err(|err| format!("{err:?}"))?;
        match action {
            Action::Send(frame) => assert_eq!(frame["type"], "input"),
            other => return Err(format!("expected input frame, got {other:?}")),
        }
    }

    // Paste in document focus produces a `paste` frame.
    match keys
        .handle(Key::Paste("snippet".to_owned()))
        .map_err(|err| format!("{err:?}"))?
    {
        Action::Send(frame) => assert_eq!(frame["type"], "paste"),
        other => return Err(format!("expected paste frame, got {other:?}")),
    }

    // Global Ctrl-R requests room/ records; Resize emits resize; Esc/CtrlC quit.
    match keys.handle(Key::CtrlR).map_err(|err| format!("{err:?}"))? {
        Action::Send(frame) => {
            assert_eq!(frame["type"], "records");
            assert_eq!(frame["prefix"], ROOM_PREFIX);
        }
        other => return Err(format!("expected records frame, got {other:?}")),
    }
    match keys
        .handle(Key::Resize(120, 40))
        .map_err(|err| format!("{err:?}"))?
    {
        Action::Send(frame) => {
            assert_eq!(frame["type"], "resize");
            assert_eq!(frame["width"], 120);
            assert_eq!(frame["height"], 40);
        }
        other => return Err(format!("expected resize frame, got {other:?}")),
    }
    assert_eq!(
        keys.handle(Key::Esc).map_err(|err| format!("{err:?}"))?,
        Action::Quit
    );
    assert_eq!(
        keys.handle(Key::CtrlC).map_err(|err| format!("{err:?}"))?,
        Action::Quit
    );
    Ok(())
}
