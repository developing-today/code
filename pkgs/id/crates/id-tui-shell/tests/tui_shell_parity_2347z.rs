//! Cross-platform CLI/TUI shell focus-cycle key routing, frame ceiling
//! enforcement, and blob-put hash validation parity tests for
//! `id-tui-shell` (Refs #12818, Refs #5855, Refs #5781).

use std::error::Error;

use id_tui_shell::frames::{
    MAX_BLOB_PUT_BYTES, MAX_CAPABILITY_BYTES, MAX_PASTE_BYTES, MAX_RESUME_TOKEN_BYTES, blob_put,
    chat, input, is_valid_blob_hash, join, paste, resize,
};
use id_tui_shell::keys::{Action, Key, Keys, ROOM_PREFIX};
use id_tui_shell::render::Focus;
use id_tui_shell::{CONTRACT_NAME, CONTRACT_VERSION, capability_statement};

#[test]
fn tui_focus_cycle_prompt_editing_and_quit_routing() -> Result<(), Box<dyn Error>> {
    assert_eq!(ROOM_PREFIX, "room/");
    let mut keys = Keys::new("cap-2347z");
    assert_eq!(keys.prompt.focus, Focus::Chat);

    assert_eq!(keys.handle(Key::Tab)?, Action::Redraw);
    assert_eq!(keys.prompt.focus, Focus::Selector);
    assert_eq!(keys.handle(Key::Tab)?, Action::Redraw);
    assert_eq!(keys.prompt.focus, Focus::Document);
    assert_eq!(keys.handle(Key::BackTab)?, Action::Redraw);
    assert_eq!(keys.prompt.focus, Focus::Selector);
    assert_eq!(keys.handle(Key::BackTab)?, Action::Redraw);
    assert_eq!(keys.prompt.focus, Focus::Chat);

    assert_eq!(keys.handle(Key::Char('r'))?, Action::Redraw);
    assert_eq!(keys.handle(Key::Char('o'))?, Action::Redraw);
    assert_eq!(keys.handle(Key::Char('c'))?, Action::Redraw);
    assert_eq!(keys.prompt.text, "roc");
    assert_eq!(keys.handle(Key::Backspace)?, Action::Redraw);
    assert_eq!(keys.prompt.text, "ro");

    assert_eq!(keys.handle(Key::Esc)?, Action::Quit);
    assert_eq!(keys.handle(Key::CtrlC)?, Action::Quit);
    Ok(())
}

#[test]
fn tui_capability_statement_frame_bounds_and_blob_hash_parity() -> Result<(), Box<dyn Error>> {
    assert_eq!(CONTRACT_NAME, "id-shell");
    assert_eq!(CONTRACT_VERSION, 1);

    let stmt = capability_statement()?;
    assert!(stmt.is_object());

    let j = join("cap-2347z", Some(4), Some("resume-2347z"))?;
    assert_eq!(j["type"], "join");
    let inp = input(b"ok", Some(2))?;
    assert_eq!(inp["type"], "input");
    assert_eq!(inp["data_hex"], "6f6b");
    let msg = chat("hello tui", None)?;
    assert_eq!(msg["type"], "chat");
    let p = paste(&"x".repeat(MAX_PASTE_BYTES), None)?;
    assert_eq!(p["type"], "paste");
    let r = resize(120, 40)?;
    assert_eq!(r["type"], "resize");

    // Out-of-contract ceilings fail closed.
    assert!(matches!(
        join(&"c".repeat(MAX_CAPABILITY_BYTES + 1), None, None),
        Err(err) if err.is_out_of_contract()
    ));
    assert!(matches!(
        join("cap-ok", Some(1), Some(&"t".repeat(MAX_RESUME_TOKEN_BYTES + 1))),
        Err(err) if err.is_out_of_contract()
    ));
    assert!(matches!(
        paste(&"p".repeat(MAX_PASTE_BYTES + 1), None),
        Err(err) if err.is_out_of_contract()
    ));
    assert!(resize(0, 24).is_err());
    assert!(resize(80, 0).is_err());

    let good_hash = "b".repeat(64);
    assert!(is_valid_blob_hash(&good_hash));
    assert!(!is_valid_blob_hash(&"B".repeat(64)));
    assert!(!is_valid_blob_hash("too-short"));
    let bp = blob_put(&good_hash, b"chunk")?;
    assert_eq!(bp["type"], "blob_put");
    assert!(blob_put(&good_hash, &vec![0u8; MAX_BLOB_PUT_BYTES + 1]).is_err());
    Ok(())
}
