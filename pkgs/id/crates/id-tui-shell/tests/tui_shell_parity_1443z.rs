//! TUI shell capability statement, join/paste/resize frame limits, and
//! module-identity contract tests for `id-tui-shell` (Refs #12818).

use id_tui_shell::frames::{
    FrameError, MAX_CAPABILITY_BYTES, MAX_PASTE_BYTES, MAX_RESUME_TOKEN_BYTES, ModuleIdentity, join,
};
use id_tui_shell::{
    CAPABILITY_STATEMENT_JSON, CONTRACT_NAME, CONTRACT_VERSION, capability_statement,
};

#[test]
fn capability_statement_json_parses_and_matches_contract_identity() -> Result<(), String> {
    if CONTRACT_NAME != "id-shell" || CONTRACT_VERSION != 1 {
        return Err(format!(
            "unexpected TUI shell contract {CONTRACT_NAME} v{CONTRACT_VERSION}"
        ));
    }
    if CAPABILITY_STATEMENT_JSON.trim().is_empty() {
        return Err("CAPABILITY_STATEMENT_JSON must be non-empty".to_owned());
    }

    let stmt = capability_statement()
        .map_err(|e| format!("capability_statement() failed to parse embedded JSON: {e}"))?;
    if !stmt.is_object() {
        return Err(format!(
            "expected JSON object capability statement, got {stmt}"
        ));
    }
    Ok(())
}

#[test]
fn join_frame_bounds_and_module_identity_invariants() -> Result<(), String> {
    if MAX_PASTE_BYTES != 4096 || MAX_CAPABILITY_BYTES != 256 || MAX_RESUME_TOKEN_BYTES != 64 {
        return Err("TUI frame limit constants drifted".to_owned());
    }

    let ident = ModuleIdentity::module("deadbeef");
    if ident.module_hash != "deadbeef" || ident.release_identity.is_some() {
        return Err(format!("unexpected ModuleIdentity: {ident:?}"));
    }

    let max_cap = "c".repeat(MAX_CAPABILITY_BYTES);
    let max_tok = "t".repeat(MAX_RESUME_TOKEN_BYTES);
    let ok_join = join(&max_cap, Some(10), Some(&max_tok))
        .map_err(|e| format!("exact-limit join rejected: {e:?}"))?;
    if ok_join["type"] != "join"
        || ok_join["capability"] != max_cap
        || ok_join["resume_token"] != max_tok
    {
        return Err(format!("unexpected join frame shape: {ok_join}"));
    }

    let over_cap = "c".repeat(MAX_CAPABILITY_BYTES + 1);
    if !matches!(
        join(&over_cap, None, None),
        Err(FrameError::OutOfContract(_))
    ) {
        return Err("oversized capability was not rejected".to_owned());
    }

    let over_tok = "t".repeat(MAX_RESUME_TOKEN_BYTES + 1);
    if !matches!(
        join("cap-ok", None, Some(&over_tok)),
        Err(FrameError::OutOfContract(_))
    ) {
        return Err("oversized resume token was not rejected".to_owned());
    }
    Ok(())
}
