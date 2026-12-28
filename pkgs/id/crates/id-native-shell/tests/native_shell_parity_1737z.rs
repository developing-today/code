//! Integration tests for `id-native-shell` F13.1 contract frames and cross-shell parity.

use id_native_shell::{
    CONTRACT_NAME, CONTRACT_VERSION, FrameError, MAX_PASTE_BYTES, MAX_RESIZE_HEIGHT,
    MAX_RESIZE_WIDTH, ShellConfig, agent_join_frame, chat_frame, input_frame,
    input_frame_with_revision, paste_frame, present, resize_frame, screen_subscribe_frame,
};
use serde_json::json;

#[test]
fn contract_constants_and_shell_config_match_cross_platform_bounds() {
    assert_eq!(CONTRACT_NAME, "shell");
    assert_eq!(CONTRACT_VERSION, 1);
    assert_eq!(MAX_PASTE_BYTES, 4096);
    assert_eq!(MAX_RESIZE_WIDTH, 500);
    assert_eq!(MAX_RESIZE_HEIGHT, 200);

    let cfg = ShellConfig::new("demo-world");
    assert_eq!(cfg.world, "demo-world");
    assert!(!cfg.key_file.is_empty());
}

#[test]
fn paste_and_resize_frames_enforce_exact_boundaries_and_error_variants() -> Result<(), FrameError> {
    let ok_paste = paste_frame(&"a".repeat(MAX_PASTE_BYTES))?;
    assert_eq!(ok_paste["type"], "paste");

    let err_paste = paste_frame(&"a".repeat(MAX_PASTE_BYTES + 1));
    assert_eq!(
        err_paste,
        Err(FrameError::PasteTooLarge {
            bytes: MAX_PASTE_BYTES + 1
        })
    );
    if let Err(err) = err_paste {
        assert!(err.to_string().contains("4096"));
    }

    let ok_resize = resize_frame(MAX_RESIZE_WIDTH, MAX_RESIZE_HEIGHT)?;
    assert_eq!(
        ok_resize,
        json!({ "type": "resize", "width": MAX_RESIZE_WIDTH, "height": MAX_RESIZE_HEIGHT })
    );

    for (w, h) in [
        (0, 10),
        (10, 0),
        (MAX_RESIZE_WIDTH + 1, 10),
        (10, MAX_RESIZE_HEIGHT + 1),
    ] {
        let err = resize_frame(w, h);
        assert_eq!(
            err,
            Err(FrameError::ResizeOutOfRange {
                width: w,
                height: h
            })
        );
        if let Err(e) = err {
            assert!(e.to_string().contains(&format!("{w}x{h}")));
        }
    }
    Ok(())
}

#[test]
fn input_chat_agent_join_subscribe_and_present_fallback_match_contract() {
    assert_eq!(
        input_frame(b"[A"),
        json!({ "type": "input", "data_hex": "1b5b41" })
    );
    assert_eq!(
        input_frame_with_revision(b"ok", 42),
        json!({ "type": "input", "data_hex": "6f6b", "screen_revision": 42 })
    );
    assert_eq!(
        chat_frame("hello"),
        json!({ "type": "chat", "text": "hello" })
    );
    assert_eq!(
        agent_join_frame("cap-1", Some(9)),
        json!({
            "type": "join",
            "capability": "cap-1",
            "after": 9,
            "agent_profile": true,
        })
    );
    assert_eq!(
        screen_subscribe_frame(Some((1, 2, 80, 24)), Some(&["focus", "alert"])),
        json!({
            "type": "screen_subscribe",
            "region": { "x": 1, "y": 2, "width": 80, "height": 24 },
            "event_classes": ["focus", "alert"],
        })
    );
    assert_eq!(
        screen_subscribe_frame(None, None),
        json!({ "type": "screen_subscribe" })
    );
    assert_eq!(present("plain fallback text", None), "plain fallback text");
}
