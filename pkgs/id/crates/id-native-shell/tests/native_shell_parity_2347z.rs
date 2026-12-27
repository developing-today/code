//! Cross-platform desktop native shell frame bounds, agent/screen-subscribe
//! parity, and local tag-suggestion command wiring tests for
//! `id-native-shell` (Refs #5855, Refs #5781).

use id_native_shell::tag_suggestions::{MAX_FILE_BYTES, MAX_SUGGESTIONS, ollama_command};
use id_native_shell::{
    CONTRACT_NAME, CONTRACT_VERSION, FrameError, MAX_PASTE_BYTES, MAX_RESIZE_HEIGHT,
    MAX_RESIZE_WIDTH, ShellConfig, agent_join_frame, chat_frame, input_frame,
    input_frame_with_revision, paste_frame, resize_frame, screen_subscribe_frame,
};
use serde_json::json;

#[test]
fn native_shell_bounds_align_with_android_and_tui_shells() -> Result<(), FrameError> {
    assert_eq!(CONTRACT_NAME, "shell");
    assert_eq!(CONTRACT_VERSION, 1);
    assert_eq!(MAX_PASTE_BYTES, 4096);
    assert_eq!(MAX_RESIZE_WIDTH, 500);
    assert_eq!(MAX_RESIZE_HEIGHT, 200);

    let cfg = ShellConfig::new("super-roc-world");
    assert_eq!(cfg.world, "super-roc-world");
    assert!(!cfg.key_file.is_empty());

    let ok_paste = paste_frame(&"z".repeat(MAX_PASTE_BYTES))?;
    assert_eq!(ok_paste["type"], "paste");
    assert_eq!(
        paste_frame(&"z".repeat(MAX_PASTE_BYTES + 1)),
        Err(FrameError::PasteTooLarge {
            bytes: MAX_PASTE_BYTES + 1
        })
    );

    let ok_resize = resize_frame(MAX_RESIZE_WIDTH, MAX_RESIZE_HEIGHT)?;
    assert_eq!(
        ok_resize,
        json!({ "type": "resize", "width": MAX_RESIZE_WIDTH, "height": MAX_RESIZE_HEIGHT })
    );
    assert_eq!(
        resize_frame(MAX_RESIZE_WIDTH + 1, 24),
        Err(FrameError::ResizeOutOfRange {
            width: MAX_RESIZE_WIDTH + 1,
            height: 24,
        })
    );
    assert_eq!(
        resize_frame(80, MAX_RESIZE_HEIGHT + 1),
        Err(FrameError::ResizeOutOfRange {
            width: 80,
            height: MAX_RESIZE_HEIGHT + 1,
        })
    );
    Ok(())
}

#[test]
fn native_shell_frames_and_tag_suggestion_wiring_match_contract() {
    assert_eq!(
        input_frame(b"roc"),
        json!({ "type": "input", "data_hex": "726f63" })
    );
    assert_eq!(
        input_frame_with_revision(b"id", 7),
        json!({ "type": "input", "data_hex": "6964", "screen_revision": 7 })
    );
    assert_eq!(
        chat_frame("parity-check"),
        json!({ "type": "chat", "text": "parity-check" })
    );
    assert_eq!(
        agent_join_frame("cap-2347z", Some(3)),
        json!({
            "type": "join",
            "capability": "cap-2347z",
            "after": 3,
            "agent_profile": true,
        })
    );
    assert_eq!(
        screen_subscribe_frame(Some((0, 0, 120, 40)), Some(&["focus"])),
        json!({
            "type": "screen_subscribe",
            "region": { "x": 0, "y": 0, "width": 120, "height": 40 },
            "event_classes": ["focus"],
        })
    );

    assert!(MAX_FILE_BYTES > 0);
    assert!(MAX_SUGGESTIONS > 0);
    let cmd = ollama_command(11434);
    assert!(!cmd.get_program().is_empty());
    let has_port = cmd.get_envs().any(|(_, val)| {
        val.and_then(|v| v.to_str())
            .is_some_and(|s| s.contains("11434"))
    });
    assert!(has_port);
}
