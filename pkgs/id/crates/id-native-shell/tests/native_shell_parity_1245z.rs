//! Native Bevy shell frame builder, bounds enforcement, agent-profile
//! subscription, and fallback presentation tests for `id_native_shell` (Refs #788).

use id_native_shell::{
    CONTRACT_NAME, CONTRACT_VERSION, FrameError, MAX_PASTE_BYTES, MAX_RESIZE_HEIGHT,
    MAX_RESIZE_WIDTH, ShellConfig, agent_join_frame, chat_frame, input_frame,
    input_frame_with_revision, paste_frame, present, resize_frame, screen_subscribe_frame,
};
use serde_json::json;

#[test]
fn shell_config_and_frame_builders_match_contract_shapes() -> Result<(), String> {
    if CONTRACT_NAME != "shell" || CONTRACT_VERSION != 1 {
        return Err(format!(
            "unexpected contract identity {CONTRACT_NAME} v{CONTRACT_VERSION}"
        ));
    }

    let cfg = ShellConfig::new("super-world");
    if cfg.world != "super-world" || cfg.key_file.is_empty() {
        return Err(format!("unexpected ShellConfig: {cfg:?}"));
    }

    let inp = input_frame(b"Ab\n");
    if inp != json!({"type": "input", "data_hex": "41620a"}) {
        return Err(format!("unexpected input_frame: {inp}"));
    }

    let rev_inp = input_frame_with_revision(b"x", 17);
    if rev_inp != json!({"type": "input", "data_hex": "78", "screen_revision": 17}) {
        return Err(format!("unexpected input_frame_with_revision: {rev_inp}"));
    }

    let chat = chat_frame("hello desktop");
    if chat != json!({"type": "chat", "text": "hello desktop"}) {
        return Err(format!("unexpected chat_frame: {chat}"));
    }

    let join = agent_join_frame("cap-token", Some(99));
    if join
        != json!({
            "type": "join",
            "capability": "cap-token",
            "after": 99,
            "agent_profile": true,
        })
    {
        return Err(format!("unexpected agent_join_frame: {join}"));
    }

    let sub = screen_subscribe_frame(Some((1, 2, 80, 24)), Some(&["focus", "form"]));
    if sub["type"] != "screen_subscribe"
        || sub["region"] != json!({"x": 1, "y": 2, "width": 80, "height": 24})
        || sub["event_classes"] != json!(["focus", "form"])
    {
        return Err(format!("unexpected screen_subscribe_frame: {sub}"));
    }

    if present("legacy-text", None) != "legacy-text" {
        return Err("present with no surface must fall back to legacy data text".to_owned());
    }
    Ok(())
}

#[test]
fn paste_and_resize_frames_enforce_exact_contract_bounds() -> Result<(), String> {
    let max_paste = "a".repeat(MAX_PASTE_BYTES);
    let ok_paste = paste_frame(&max_paste)
        .map_err(|err| format!("exact MAX_PASTE_BYTES should succeed: {err}"))?;
    if ok_paste["type"] != "paste" {
        return Err("expected paste frame type".to_owned());
    }

    let too_big = "a".repeat(MAX_PASTE_BYTES + 1);
    if paste_frame(&too_big)
        != Err(FrameError::PasteTooLarge {
            bytes: MAX_PASTE_BYTES + 1,
        })
    {
        return Err("oversized paste must fail with FrameError::PasteTooLarge".to_owned());
    }

    let ok_resize = resize_frame(MAX_RESIZE_WIDTH, MAX_RESIZE_HEIGHT)
        .map_err(|err| format!("exact max resize should succeed: {err}"))?;
    if ok_resize
        != json!({
            "type": "resize",
            "width": MAX_RESIZE_WIDTH,
            "height": MAX_RESIZE_HEIGHT,
        })
    {
        return Err(format!("unexpected resize frame: {ok_resize}"));
    }

    for (w, h) in [
        (0, 24),
        (80, 0),
        (MAX_RESIZE_WIDTH + 1, 24),
        (80, MAX_RESIZE_HEIGHT + 1),
    ] {
        if resize_frame(w, h)
            != Err(FrameError::ResizeOutOfRange {
                width: w,
                height: h,
            })
        {
            return Err(format!("resize ({w}, {h}) must fail with ResizeOutOfRange"));
        }
    }
    Ok(())
}
