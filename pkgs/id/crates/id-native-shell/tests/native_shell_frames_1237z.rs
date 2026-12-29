//! Cross-platform shell contract frame and fallback tests for `id-native-shell`.
//!
//! Verifies the F13.1/revision-11 shell contract helpers (`input_frame`,
//! `input_frame_with_revision`, `paste_frame`, `resize_frame`, `chat_frame`,
//! `agent_join_frame`, `screen_subscribe_frame`, `present`, `ShellConfig`)
//! purely in-memory with zero windowing or network dependencies.

use id_native_shell::{
    CONTRACT_NAME, CONTRACT_VERSION, FrameError, MAX_PASTE_BYTES, MAX_RESIZE_HEIGHT,
    MAX_RESIZE_WIDTH, ShellConfig, agent_join_frame, chat_frame, input_frame,
    input_frame_with_revision, paste_frame, present, resize_frame, screen_subscribe_frame,
};
use serde_json::json;

#[test]
fn contract_constants_and_shell_config_defaults_are_stable() {
    assert_eq!(CONTRACT_NAME, "shell");
    assert_eq!(CONTRACT_VERSION, 1);

    let cfg = ShellConfig::new("alpha-world");
    assert_eq!(cfg.world, "alpha-world");
    assert!(!cfg.key_file.is_empty());
}

#[test]
fn input_frame_and_revision_frame_encode_all_bytes_as_lowercase_hex() {
    assert_eq!(input_frame(&[]), json!({ "type": "input", "data_hex": "" }));
    assert_eq!(
        input_frame(&[0x00, 0x0a, 0x7f, 0xab, 0xff]),
        json!({ "type": "input", "data_hex": "000a7fabff" })
    );

    let rev = input_frame_with_revision(b"ok", 42);
    assert_eq!(
        rev,
        json!({
            "type": "input",
            "data_hex": "6f6b",
            "screen_revision": 42
        })
    );
}

#[test]
fn paste_frame_enforces_exact_utf8_byte_bound_and_display_message() {
    // Empty and exact MAX_PASTE_BYTES ASCII payloads succeed.
    assert_eq!(paste_frame(""), Ok(json!({ "type": "paste", "text": "" })));
    let exact_ascii = "a".repeat(MAX_PASTE_BYTES);
    assert_eq!(
        paste_frame(&exact_ascii),
        Ok(json!({ "type": "paste", "text": exact_ascii }))
    );

    // One byte over MAX_PASTE_BYTES fails with exact byte count.
    let over_ascii = "a".repeat(MAX_PASTE_BYTES + 1);
    let err = paste_frame(&over_ascii);
    assert_eq!(
        err,
        Err(FrameError::PasteTooLarge {
            bytes: MAX_PASTE_BYTES + 1
        })
    );
    if let Err(frame_err) = err {
        let msg = frame_err.to_string();
        assert!(msg.contains(&(MAX_PASTE_BYTES + 1).to_string()));
        assert!(msg.contains(&MAX_PASTE_BYTES.to_string()));
    }

    // Multi-byte UTF-8: 4-byte emoji repeated 1024 times == 4096 bytes (ok), 1025 times == 4100 bytes (err).
    let exact_utf8 = "🦀".repeat(MAX_PASTE_BYTES / 4);
    assert_eq!(exact_utf8.len(), MAX_PASTE_BYTES);
    assert!(paste_frame(&exact_utf8).is_ok());

    let over_utf8 = format!("{exact_utf8}🦀");
    assert_eq!(
        paste_frame(&over_utf8),
        Err(FrameError::PasteTooLarge {
            bytes: MAX_PASTE_BYTES + 4
        })
    );
}

#[test]
fn resize_frame_enforces_min_and_max_bounds_and_display_message() {
    assert_eq!(
        resize_frame(1, 1),
        Ok(json!({ "type": "resize", "width": 1, "height": 1 }))
    );
    assert_eq!(
        resize_frame(MAX_RESIZE_WIDTH, MAX_RESIZE_HEIGHT),
        Ok(json!({
            "type": "resize",
            "width": MAX_RESIZE_WIDTH,
            "height": MAX_RESIZE_HEIGHT
        }))
    );

    assert_eq!(
        resize_frame(0, 24),
        Err(FrameError::ResizeOutOfRange {
            width: 0,
            height: 24
        })
    );
    assert_eq!(
        resize_frame(80, 0),
        Err(FrameError::ResizeOutOfRange {
            width: 80,
            height: 0
        })
    );
    assert_eq!(
        resize_frame(MAX_RESIZE_WIDTH + 1, 24),
        Err(FrameError::ResizeOutOfRange {
            width: MAX_RESIZE_WIDTH + 1,
            height: 24
        })
    );
    let height_err = resize_frame(80, MAX_RESIZE_HEIGHT + 1);
    assert_eq!(
        height_err,
        Err(FrameError::ResizeOutOfRange {
            width: 80,
            height: MAX_RESIZE_HEIGHT + 1
        })
    );
    if let Err(frame_err) = height_err {
        let msg = frame_err.to_string();
        assert!(msg.contains("80x201"));
        assert!(msg.contains(&MAX_RESIZE_WIDTH.to_string()));
        assert!(msg.contains(&MAX_RESIZE_HEIGHT.to_string()));
    }
}

#[test]
fn chat_agent_join_screen_subscribe_and_present_fallback_match_contract() {
    assert_eq!(
        chat_frame("hello world"),
        json!({ "type": "chat", "text": "hello world" })
    );

    assert_eq!(
        agent_join_frame("cap-abc", None),
        json!({
            "type": "join",
            "capability": "cap-abc",
            "after": null,
            "agent_profile": true
        })
    );
    assert_eq!(
        agent_join_frame("cap-abc", Some(99)),
        json!({
            "type": "join",
            "capability": "cap-abc",
            "after": 99,
            "agent_profile": true
        })
    );

    // All 4 combinations of optional region and event_classes
    assert_eq!(
        screen_subscribe_frame(None, None),
        json!({ "type": "screen_subscribe" })
    );
    assert_eq!(
        screen_subscribe_frame(Some((2, 4, 80, 24)), None),
        json!({
            "type": "screen_subscribe",
            "region": { "x": 2, "y": 4, "width": 80, "height": 24 }
        })
    );
    assert_eq!(
        screen_subscribe_frame(None, Some(&[])),
        json!({
            "type": "screen_subscribe",
            "event_classes": []
        })
    );
    assert_eq!(
        screen_subscribe_frame(Some((0, 0, 40, 12)), Some(&["chat", "presence"])),
        json!({
            "type": "screen_subscribe",
            "region": { "x": 0, "y": 0, "width": 40, "height": 12 },
            "event_classes": ["chat", "presence"]
        })
    );

    // Legacy fallback returns data verbatim when no typed surface is present.
    assert_eq!(present("fallback text", None), "fallback text");
    assert_eq!(present("", None), "");
}
