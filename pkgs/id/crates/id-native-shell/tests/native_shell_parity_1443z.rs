//! Native Bevy shell paste/resize boundary guards, revision-tagged input
//! frames, and agent-profile subscription tests for `id-native-shell`
//! (Refs #788, Refs #12657).

use id_native_shell::{
    CONTRACT_NAME, CONTRACT_VERSION, FrameError, MAX_PASTE_BYTES, MAX_RESIZE_HEIGHT,
    MAX_RESIZE_WIDTH, ShellConfig, agent_join_frame, chat_frame, input_frame,
    input_frame_with_revision, paste_frame, present, resize_frame, screen_subscribe_frame,
};
use serde_json::json;

#[test]
fn paste_and_resize_frame_bounds_enforce_contract_ceilings() -> Result<(), String> {
    if CONTRACT_NAME != "shell" || CONTRACT_VERSION != 1 {
        return Err(format!(
            "unexpected shell contract {CONTRACT_NAME} v{CONTRACT_VERSION}"
        ));
    }

    let exact_paste = "a".repeat(MAX_PASTE_BYTES);
    let ok_paste = paste_frame(&exact_paste)
        .map_err(|e| format!("exact MAX_PASTE_BYTES paste rejected: {e:?}"))?;
    if ok_paste["type"] != "paste" || ok_paste["text"] != exact_paste {
        return Err("exact-limit paste frame shape mismatch".to_owned());
    }

    let over_paste = "a".repeat(MAX_PASTE_BYTES + 1);
    if !matches!(
        paste_frame(&over_paste),
        Err(FrameError::PasteTooLarge { .. })
    ) {
        return Err("oversized paste was not rejected with FrameError::PasteTooLarge".to_owned());
    }

    let ok_resize = resize_frame(MAX_RESIZE_WIDTH, MAX_RESIZE_HEIGHT)
        .map_err(|e| format!("max valid resize rejected: {e:?}"))?;
    if ok_resize
        != json!({"type": "resize", "width": MAX_RESIZE_WIDTH, "height": MAX_RESIZE_HEIGHT})
    {
        return Err(format!("unexpected resize frame: {ok_resize}"));
    }

    for (w, h) in [
        (0, 24),
        (80, 0),
        (MAX_RESIZE_WIDTH + 1, 24),
        (80, MAX_RESIZE_HEIGHT + 1),
    ] {
        if resize_frame(w, h).is_ok() {
            return Err(format!("out-of-bounds resize ({w}x{h}) was accepted"));
        }
    }
    Ok(())
}

#[test]
fn native_shell_session_frames_and_fallback_presentation() -> Result<(), String> {
    let cfg = ShellConfig::new("super-roc-desktop");
    if cfg.world != "super-roc-desktop" {
        return Err(format!("unexpected ShellConfig world: {}", cfg.world));
    }

    let raw_in = input_frame(b"hi");
    if raw_in != json!({"type": "input", "data_hex": "6869"}) {
        return Err(format!("unexpected input_frame: {raw_in}"));
    }

    let rev_in = input_frame_with_revision(b"!", 42);
    if rev_in != json!({"type": "input", "data_hex": "21", "screen_revision": 42}) {
        return Err(format!("unexpected input_frame_with_revision: {rev_in}"));
    }

    let chat = chat_frame("desktop parity check");
    if chat != json!({"type": "chat", "text": "desktop parity check"}) {
        return Err(format!("unexpected chat_frame: {chat}"));
    }

    let join = agent_join_frame("cap-desktop", None);
    if join["type"] != "join"
        || join["capability"] != "cap-desktop"
        || join["agent_profile"] != true
    {
        return Err(format!("unexpected agent_join_frame: {join}"));
    }

    let sub = screen_subscribe_frame(None, Some(&["view"]));
    if sub["type"] != "screen_subscribe" || sub["event_classes"] != json!(["view"]) {
        return Err(format!("unexpected screen_subscribe_frame: {sub}"));
    }

    if present("plain-fallback", None) != "plain-fallback" {
        return Err("present(data, None) did not pass through raw text".to_owned());
    }
    Ok(())
}
