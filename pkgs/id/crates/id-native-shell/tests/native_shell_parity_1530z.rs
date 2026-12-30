//! Desktop native shell frame schema, exact paste/resize bounds, agent join,
//! and fallback presentation parity tests for `id-native-shell`
//! (Refs #5781, #13403).

use id_native_shell::{
    CONTRACT_NAME, CONTRACT_VERSION, FrameError, MAX_PASTE_BYTES, MAX_RESIZE_HEIGHT,
    MAX_RESIZE_WIDTH, ShellConfig, agent_join_frame, chat_frame, input_frame,
    input_frame_with_revision, paste_frame, present, resize_frame, screen_subscribe_frame,
};
use serde_json::json;

#[test]
fn native_shell_frame_builders_and_fallback_present_parity() {
    assert_eq!(CONTRACT_NAME, "shell");
    assert_eq!(CONTRACT_VERSION, 1);

    let cfg = ShellConfig::new("super-roc-desktop");
    assert_eq!(cfg.world, "super-roc-desktop");
    assert!(!cfg.key_file.is_empty());

    assert_eq!(
        input_frame(b"OK"),
        json!({"type": "input", "data_hex": "4f4b"})
    );
    assert_eq!(
        input_frame_with_revision(b"!", 42),
        json!({"type": "input", "data_hex": "21", "screen_revision": 42})
    );
    assert_eq!(
        chat_frame("parity check"),
        json!({"type": "chat", "text": "parity check"})
    );
    assert_eq!(
        agent_join_frame("cap-1530z", Some(7)),
        json!({
            "type": "join",
            "capability": "cap-1530z",
            "after": 7,
            "agent_profile": true,
        })
    );

    let sub = screen_subscribe_frame(Some((0, 0, 120, 40)), Some(&["focus", "input"]));
    assert_eq!(sub["type"], "screen_subscribe");
    assert_eq!(
        sub["region"],
        json!({"x": 0, "y": 0, "width": 120, "height": 40})
    );
    assert_eq!(sub["event_classes"], json!(["focus", "input"]));

    assert_eq!(present("fallback-body", None), "fallback-body");
}

#[test]
fn native_shell_paste_and_resize_enforce_exact_ceilings() -> Result<(), String> {
    let ok_paste = paste_frame(&"x".repeat(MAX_PASTE_BYTES))
        .map_err(|err| format!("max paste rejected: {err}"))?;
    assert_eq!(ok_paste["type"], "paste");

    assert_eq!(
        paste_frame(&"x".repeat(MAX_PASTE_BYTES + 1)),
        Err(FrameError::PasteTooLarge {
            bytes: MAX_PASTE_BYTES + 1,
        })
    );

    let ok_resize = resize_frame(MAX_RESIZE_WIDTH, MAX_RESIZE_HEIGHT)
        .map_err(|err| format!("max resize rejected: {err}"))?;
    assert_eq!(
        ok_resize,
        json!({
            "type": "resize",
            "width": MAX_RESIZE_WIDTH,
            "height": MAX_RESIZE_HEIGHT,
        })
    );

    for (w, h) in [
        (0, 10),
        (10, 0),
        (MAX_RESIZE_WIDTH + 1, 10),
        (10, MAX_RESIZE_HEIGHT + 1),
    ] {
        assert_eq!(
            resize_frame(w, h),
            Err(FrameError::ResizeOutOfRange {
                width: w,
                height: h
            })
        );
    }
    Ok(())
}
