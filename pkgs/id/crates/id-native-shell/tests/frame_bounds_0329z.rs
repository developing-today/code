//! Contract tests for `id_native_shell` F13.1 client frame builders, paste and
//! resize bounds, and agent-profile `screen_subscribe` / `join` frames.

use id_native_shell::{
    CONTRACT_NAME, CONTRACT_VERSION, FrameError, MAX_PASTE_BYTES, MAX_RESIZE_HEIGHT,
    MAX_RESIZE_WIDTH, ShellConfig, agent_join_frame, chat_frame, input_frame, paste_frame,
    resize_frame, screen_subscribe_frame,
};

#[test]
fn paste_frame_enforces_exact_max_byte_bound() -> Result<(), String> {
    assert_eq!(CONTRACT_NAME, "shell");
    assert_eq!(CONTRACT_VERSION, 1);

    let at_limit = "x".repeat(MAX_PASTE_BYTES);
    let ok = paste_frame(&at_limit).map_err(|e| format!("{e}"))?;
    assert_eq!(ok["type"], "paste");
    assert_eq!(ok["text"], at_limit);

    let over_limit = "x".repeat(MAX_PASTE_BYTES + 1);
    let err = paste_frame(&over_limit);
    assert_eq!(
        err,
        Err(FrameError::PasteTooLarge {
            bytes: MAX_PASTE_BYTES + 1
        })
    );
    Ok(())
}

#[test]
fn resize_frame_enforces_min_and_max_dimension_bounds() -> Result<(), String> {
    let min_ok = resize_frame(1, 1).map_err(|e| format!("{e}"))?;
    assert_eq!(min_ok["type"], "resize");
    assert_eq!(min_ok["width"], 1);
    assert_eq!(min_ok["height"], 1);

    let max_ok = resize_frame(MAX_RESIZE_WIDTH, MAX_RESIZE_HEIGHT).map_err(|e| format!("{e}"))?;
    assert_eq!(max_ok["width"], MAX_RESIZE_WIDTH);
    assert_eq!(max_ok["height"], MAX_RESIZE_HEIGHT);

    for (w, h) in [
        (0, 24),
        (80, 0),
        (MAX_RESIZE_WIDTH + 1, 24),
        (80, MAX_RESIZE_HEIGHT + 1),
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

#[test]
fn input_chat_agent_join_and_screen_subscribe_frames_match_contract_shape() {
    let input = input_frame(&[0x1b, 0x5b, 0x41]);
    assert_eq!(input["type"], "input");
    assert_eq!(input["data_hex"], "1b5b41");

    let chat = chat_frame("hello world");
    assert_eq!(chat["type"], "chat");
    assert_eq!(chat["text"], "hello world");

    let join = agent_join_frame("cap-token", Some(42));
    assert_eq!(join["type"], "join");
    assert_eq!(join["capability"], "cap-token");
    assert_eq!(join["after"], 42);
    assert_eq!(join["agent_profile"], true);

    let sub_empty = screen_subscribe_frame(None, None);
    assert_eq!(sub_empty["type"], "screen_subscribe");
    assert!(sub_empty.get("region").is_none());
    assert!(sub_empty.get("event_classes").is_none());

    let sub_full = screen_subscribe_frame(Some((2, 4, 80, 24)), Some(&["form", "chat"]));
    assert_eq!(sub_full["region"]["x"], 2);
    assert_eq!(sub_full["region"]["y"], 4);
    assert_eq!(sub_full["region"]["width"], 80);
    assert_eq!(sub_full["region"]["height"], 24);
    assert_eq!(sub_full["event_classes"][0], "form");
    assert_eq!(sub_full["event_classes"][1], "chat");

    let cfg = ShellConfig::new("demo-world");
    assert_eq!(cfg.world, "demo-world");
    assert!(!cfg.key_file.is_empty());
}
