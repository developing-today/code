//! Contract tests for `id-native-shell` F13.1/F13.6 frame builders, bounds,
//! and presenter fallback semantics (Refs #788, #6300).

use std::error::Error;

use id::world_presentation::parse_surface;
use id_native_shell::{
    CONTRACT_NAME, CONTRACT_VERSION, FrameError, MAX_PASTE_BYTES, MAX_RESIZE_HEIGHT,
    MAX_RESIZE_WIDTH, ShellConfig, agent_join_frame, chat_frame, input_frame,
    input_frame_with_revision, paste_frame, present, resize_frame, screen_subscribe_frame,
};
use serde_json::json;

#[test]
fn contract_constants_and_shell_config_match_cli_key_policy() {
    assert_eq!(CONTRACT_NAME, "shell");
    assert_eq!(CONTRACT_VERSION, 1);

    let cfg = ShellConfig::new("workspace-alpha");
    assert_eq!(cfg.world, "workspace-alpha");
    assert_eq!(cfg.key_file, id::CLIENT_KEY_FILE);
}

#[test]
fn input_and_revisioned_input_frames_hex_encode_bytes_lowercase() {
    assert_eq!(
        input_frame(&[0x00, 0x0a, 0x1b, 0x7f, 0xff]),
        json!({ "type": "input", "data_hex": "000a1b7fff" })
    );
    assert_eq!(
        input_frame_with_revision(b"ok", 42),
        json!({
            "type": "input",
            "data_hex": "6f6b",
            "screen_revision": 42u64,
        })
    );
}

#[test]
fn paste_frame_enforces_utf8_byte_bound_and_formats_error() -> Result<(), Box<dyn Error>> {
    let at_bound = "a".repeat(MAX_PASTE_BYTES);
    assert_eq!(
        paste_frame(&at_bound)?,
        json!({ "type": "paste", "text": at_bound })
    );

    // 4-byte UTF-8 emoji: 1025 * 4 = 4100 > MAX_PASTE_BYTES (4096)
    let multibyte_over = "\u{1f600}".repeat(1025);
    let err = paste_frame(&multibyte_over);
    assert_eq!(
        err,
        Err(FrameError::PasteTooLarge {
            bytes: multibyte_over.len()
        })
    );
    if let Err(e) = err {
        let msg = format!("{e}");
        assert!(msg.contains("4100"), "unexpected error: {msg}");
    }
    Ok(())
}

#[test]
fn resize_frame_enforces_inclusive_bounds_and_formats_error() -> Result<(), Box<dyn Error>> {
    assert_eq!(
        resize_frame(1, 1)?,
        json!({ "type": "resize", "width": 1, "height": 1 })
    );
    assert_eq!(
        resize_frame(MAX_RESIZE_WIDTH, MAX_RESIZE_HEIGHT)?,
        json!({
            "type": "resize",
            "width": MAX_RESIZE_WIDTH,
            "height": MAX_RESIZE_HEIGHT,
        })
    );

    for (w, h) in [
        (0, 1),
        (1, 0),
        (0, 0),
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
            assert!(!format!("{e}").is_empty());
        }
    }
    Ok(())
}

#[test]
fn chat_agent_join_and_screen_subscribe_frames_match_contract_schema() {
    assert_eq!(
        chat_frame("hello world"),
        json!({ "type": "chat", "text": "hello world" })
    );

    assert_eq!(
        agent_join_frame("cap-token", None),
        json!({
            "type": "join",
            "capability": "cap-token",
            "after": null,
            "agent_profile": true,
        })
    );
    assert_eq!(
        agent_join_frame("cap-token", Some(99)),
        json!({
            "type": "join",
            "capability": "cap-token",
            "after": 99u64,
            "agent_profile": true,
        })
    );

    assert_eq!(
        screen_subscribe_frame(None, None),
        json!({ "type": "screen_subscribe" })
    );
    assert_eq!(
        screen_subscribe_frame(Some((2, 3, 80, 24)), None),
        json!({
            "type": "screen_subscribe",
            "region": { "x": 2, "y": 3, "width": 80, "height": 24 },
        })
    );
    assert_eq!(
        screen_subscribe_frame(None, Some(&[])),
        json!({
            "type": "screen_subscribe",
            "event_classes": [],
        })
    );
    assert_eq!(
        screen_subscribe_frame(Some((0, 0, 40, 12)), Some(&["status", "alert"])),
        json!({
            "type": "screen_subscribe",
            "region": { "x": 0, "y": 0, "width": 40, "height": 12 },
            "event_classes": ["status", "alert"],
        })
    );
}

#[test]
fn present_uses_typed_surface_projection_or_falls_back_to_legacy_data() -> Result<(), Box<dyn Error>>
{
    assert_eq!(present("plain fallback", None), "plain fallback");

    let parsed = parse_surface(r#"{"kind":"text","version":1,"lines":["alpha","beta"]}"#)?;
    assert!(parsed.is_some());
    if let Some(surface) = parsed {
        assert_eq!(present("ignored legacy", Some(&surface)), "alpha\nbeta");
    }
    Ok(())
}
