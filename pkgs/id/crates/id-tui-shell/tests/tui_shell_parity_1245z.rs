//! Terminal TUI shell capability statement, contract-checked frame builders,
//! and bound enforcement tests for `id_tui_shell` (Refs #12818).

use id_tui_shell::frames::{
    MAX_BLOB_PUT_BYTES, MAX_CAPABILITY_BYTES, MAX_PASTE_BYTES, MAX_RESUME_TOKEN_BYTES, blob_put,
    chat, input, is_valid_blob_hash, join, paste, resize,
};
use id_tui_shell::{CONTRACT_NAME, CONTRACT_VERSION, capability_statement};

#[test]
fn capability_statement_parses_and_matches_contract_identity() -> Result<(), String> {
    if CONTRACT_NAME != "id-shell" || CONTRACT_VERSION != 1 {
        return Err(format!(
            "unexpected TUI contract identity {CONTRACT_NAME} v{CONTRACT_VERSION}"
        ));
    }
    let stmt = capability_statement()
        .map_err(|err| format!("capability_statement parse failed: {err}"))?;
    if !stmt.is_object() {
        return Err("capability_statement must parse to a JSON object".to_owned());
    }
    Ok(())
}

#[test]
fn tui_frame_builders_validate_against_contract_and_reject_oversized_inputs() -> Result<(), String>
{
    let join_ok =
        join("cap-tui-1245z", None, None).map_err(|err| format!("fresh join failed: {err}"))?;
    if join_ok["type"] != "join" || join_ok["capability"] != "cap-tui-1245z" {
        return Err(format!("unexpected join frame: {join_ok}"));
    }

    let bad_cap = "c".repeat(MAX_CAPABILITY_BYTES + 1);
    match join(&bad_cap, None, None) {
        Err(err) if err.is_out_of_contract() => {}
        other => {
            return Err(format!(
                "oversized capability must fail OutOfContract, got {other:?}"
            ));
        }
    }

    let bad_token = "t".repeat(MAX_RESUME_TOKEN_BYTES + 1);
    match join("cap-ok", Some(5), Some(&bad_token)) {
        Err(err) if err.is_out_of_contract() => {}
        other => {
            return Err(format!(
                "oversized resume_token must fail OutOfContract, got {other:?}"
            ));
        }
    }

    let inp = input(b"hi", Some(3)).map_err(|err| format!("input frame failed: {err}"))?;
    if inp["type"] != "input" || inp["data_hex"] != "6869" || inp["screen_revision"] != 3 {
        return Err(format!("unexpected input frame: {inp}"));
    }

    let chat_msg = chat("hello tui", None).map_err(|err| format!("chat frame failed: {err}"))?;
    if chat_msg["type"] != "chat" || chat_msg["text"] != "hello tui" {
        return Err(format!("unexpected chat frame: {chat_msg}"));
    }

    let ok_paste = paste("clip", None).map_err(|err| format!("paste failed: {err}"))?;
    if ok_paste["type"] != "paste" {
        return Err(format!("unexpected paste frame: {ok_paste}"));
    }
    let huge_paste = "p".repeat(MAX_PASTE_BYTES + 1);
    match paste(&huge_paste, None) {
        Err(err) if err.is_out_of_contract() => {}
        other => {
            return Err(format!(
                "oversized paste must fail OutOfContract, got {other:?}"
            ));
        }
    }

    let ok_resize = resize(120, 40).map_err(|err| format!("resize failed: {err}"))?;
    if ok_resize["type"] != "resize" || ok_resize["width"] != 120 || ok_resize["height"] != 40 {
        return Err(format!("unexpected resize frame: {ok_resize}"));
    }
    if resize(0, 40).is_ok() {
        return Err("zero-width resize must fail".to_owned());
    }

    let valid_hash = "0".repeat(64);
    if !is_valid_blob_hash(&valid_hash) || is_valid_blob_hash("ABCD") {
        return Err("is_valid_blob_hash must enforce 64 lowercase hex chars".to_owned());
    }
    let ok_blob =
        blob_put(&valid_hash, b"small").map_err(|err| format!("blob_put failed: {err}"))?;
    if ok_blob["type"] != "blob_put" {
        return Err(format!("unexpected blob_put frame: {ok_blob}"));
    }
    let huge_blob = vec![0u8; MAX_BLOB_PUT_BYTES + 1];
    if blob_put(&valid_hash, &huge_blob).is_ok() {
        return Err("oversized blob_put must be rejected".to_owned());
    }
    Ok(())
}
