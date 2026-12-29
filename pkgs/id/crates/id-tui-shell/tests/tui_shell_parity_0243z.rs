//! Cross-platform F13.1 shell-contract frame bounds, form answer parsing,
//! and capability-statement parity tests for `id-tui-shell`
//! (Refs #12818, #1071).

use id_tui_shell::form::{ANSWER_HINT, CANCEL, is_answer};
use id_tui_shell::frames::{
    FrameError, MAX_ACTION_BYTES, MAX_BLOB_HASH_BYTES, MAX_BLOB_PUT_BYTES, MAX_CAPABILITY_BYTES,
    MAX_FORM_ID_BYTES, MAX_PASTE_BYTES, MAX_PRESENTATION_TOKEN_BYTES, MAX_RESUME_TOKEN_BYTES,
    ModuleIdentity, blob_put, chat, form_result, info, input, is_valid_blob_hash, join, paste,
    resize,
};
use id_tui_shell::{CONTRACT_NAME, CONTRACT_VERSION, capability_statement};
use serde_json::{Map, Value};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn tui_shell_capability_statement_and_form_answer_parity() -> TestResult {
    let stmt = capability_statement()?;
    assert!(stmt.is_object());
    assert_eq!(CONTRACT_NAME, "id-shell");
    assert_eq!(CONTRACT_VERSION, 1);

    assert_eq!(CANCEL, "/cancel");
    assert!(!ANSWER_HINT.is_empty());
    assert!(is_answer("/cancel"));
    assert!(is_answer(r#"{"action":"confirm","values":{"ok":true}}"#));
    assert!(!is_answer("plain chat line"));
    assert!(!is_answer("key=value"));
    assert!(!is_answer(""));
    Ok(())
}

#[test]
fn tui_shell_frame_builders_and_blob_hash_bounds_are_fail_closed() -> TestResult {
    let join_ok = join("cap-tui-1", Some(12), Some("resume-tok"))?;
    assert_eq!(join_ok["type"], "join");
    assert_eq!(join_ok["capability"], "cap-tui-1");

    let info_ok = info("cap-tui-1")?;
    assert_eq!(info_ok["type"], "info");

    let chat_ok = chat("hello world", Some(3))?;
    assert_eq!(chat_ok["type"], "chat");
    assert_eq!(chat_ok["text"], "hello world");

    let input_ok = input(b"\x1b[A", Some(4))?;
    assert_eq!(input_ok["type"], "input");
    assert_eq!(input_ok["data_hex"], "1b5b41");

    let resize_ok = resize(120, 40)?;
    assert_eq!(resize_ok["type"], "resize");
    assert_eq!(resize_ok["width"], 120);
    assert_eq!(resize_ok["height"], 40);

    // Out-of-bounds terminal resize rejected by F13.1 contract.
    assert!(matches!(resize(0, 40), Err(FrameError::OutOfContract(_))));
    assert!(matches!(resize(501, 40), Err(FrameError::OutOfContract(_))));
    assert!(matches!(resize(80, 201), Err(FrameError::OutOfContract(_))));

    // Exact paste boundary accepted; +1 byte refused rather than truncated.
    let max_paste = "a".repeat(MAX_PASTE_BYTES);
    let paste_ok = paste(&max_paste, None)?;
    assert_eq!(paste_ok["type"], "paste");
    let over_paste = "a".repeat(MAX_PASTE_BYTES + 1);
    assert!(matches!(
        paste(&over_paste, None),
        Err(FrameError::OutOfContract(_))
    ));

    // Blob hash validation requires exactly 64 lowercase hex bytes.
    let valid_hash = "a".repeat(MAX_BLOB_HASH_BYTES);
    let upper_hash = "A".repeat(MAX_BLOB_HASH_BYTES);
    let short_hash = "a".repeat(MAX_BLOB_HASH_BYTES - 1);
    assert!(is_valid_blob_hash(&valid_hash));
    assert!(!is_valid_blob_hash(&upper_hash));
    assert!(!is_valid_blob_hash(&short_hash));

    let blob_ok = blob_put(&valid_hash, b"payload")?;
    assert_eq!(blob_ok["type"], "blob_put");
    assert_eq!(blob_ok["hash"], valid_hash);
    assert!(matches!(
        blob_put(&upper_hash, b"payload"),
        Err(FrameError::OutOfContract(_))
    ));
    let over_blob = vec![0x42_u8; MAX_BLOB_PUT_BYTES + 1];
    assert!(matches!(
        blob_put(&valid_hash, &over_blob),
        Err(FrameError::OutOfContract(_))
    ));
    Ok(())
}

#[test]
fn tui_shell_form_result_and_module_identity_enforce_field_limits() -> TestResult {
    let ident = ModuleIdentity::module("0123456789abcdef");
    assert_eq!(ident.module_hash, "0123456789abcdef");
    assert!(ident.release_identity.is_none());

    let mut values = Map::new();
    values.insert("choice".to_owned(), Value::String("yes".to_owned()));

    let ok = form_result("form-1", "a1b2c3d4", "submit", &values, Some(9))?;
    assert_eq!(ok["type"], "form_result");
    assert_eq!(ok["form_id"], "form-1");
    assert_eq!(ok["action"], "submit");

    let over_form = "f".repeat(MAX_FORM_ID_BYTES + 1);
    assert!(matches!(
        form_result(&over_form, "tok-1", "submit", &values, None),
        Err(FrameError::OutOfContract(_))
    ));

    let over_tok = "t".repeat(MAX_PRESENTATION_TOKEN_BYTES + 1);
    assert!(matches!(
        form_result("form-1", &over_tok, "submit", &values, None),
        Err(FrameError::OutOfContract(_))
    ));

    let over_action = "a".repeat(MAX_ACTION_BYTES + 1);
    assert!(matches!(
        form_result("form-1", "tok-1", &over_action, &values, None),
        Err(FrameError::OutOfContract(_))
    ));

    let over_cap = "c".repeat(MAX_CAPABILITY_BYTES + 1);
    assert!(matches!(
        join(&over_cap, None, None),
        Err(FrameError::OutOfContract(_))
    ));

    let over_resume = "r".repeat(MAX_RESUME_TOKEN_BYTES + 1);
    assert!(matches!(
        join("cap-ok", None, Some(&over_resume)),
        Err(FrameError::OutOfContract(_))
    ));
    Ok(())
}
