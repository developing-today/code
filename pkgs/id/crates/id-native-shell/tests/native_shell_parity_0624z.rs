//! Integration tests for native reference shell F13.1 contract frame builders (Refs #788).

use std::error::Error;

use id_native_shell::{
    CONTRACT_NAME, CONTRACT_VERSION, FrameError, MAX_PASTE_BYTES, MAX_RESIZE_HEIGHT,
    MAX_RESIZE_WIDTH, ShellConfig, agent_join_frame, chat_frame, input_frame, paste_frame,
    resize_frame,
};

#[test]
fn native_shell_contract_bounds_and_frame_builders_match_f13_1() {
    assert_eq!(CONTRACT_NAME, "shell");
    assert_eq!(CONTRACT_VERSION, 1);
    assert_eq!(MAX_PASTE_BYTES, 4096);
    assert_eq!(MAX_RESIZE_WIDTH, 500);
    assert_eq!(MAX_RESIZE_HEIGHT, 200);

    let cfg = ShellConfig::new("lobby");
    assert_eq!(cfg.world, "lobby");
    assert!(!cfg.key_file.is_empty());

    let key = input_frame(b"\x1b[A");
    assert_eq!(key["type"], "input");
    assert_eq!(key["data_hex"], "1b5b41");

    let chat = chat_frame("hello world");
    assert_eq!(chat["type"], "chat");
    assert_eq!(chat["text"], "hello world");

    let join = agent_join_frame("cap-token", Some(42));
    assert_eq!(join["type"], "join");
    assert_eq!(join["capability"], "cap-token");
    assert_eq!(join["after"], 42);
    assert_eq!(join["agent_profile"], true);
}

#[test]
fn native_shell_paste_and_resize_enforce_exact_contract_limits() -> Result<(), Box<dyn Error>> {
    let at_cap = "a".repeat(MAX_PASTE_BYTES);
    let pasted = paste_frame(&at_cap)?;
    assert_eq!(pasted["type"], "paste");
    assert_eq!(pasted["text"], at_cap);

    let over_cap = "a".repeat(MAX_PASTE_BYTES + 1);
    assert_eq!(
        paste_frame(&over_cap),
        Err(FrameError::PasteTooLarge {
            bytes: MAX_PASTE_BYTES + 1,
        })
    );

    let min_resize = resize_frame(1, 1)?;
    assert_eq!(min_resize["type"], "resize");
    assert_eq!(min_resize["width"], 1);
    assert_eq!(min_resize["height"], 1);

    let max_resize = resize_frame(MAX_RESIZE_WIDTH, MAX_RESIZE_HEIGHT)?;
    assert_eq!(max_resize["width"], MAX_RESIZE_WIDTH);
    assert_eq!(max_resize["height"], MAX_RESIZE_HEIGHT);

    assert_eq!(
        resize_frame(0, 10),
        Err(FrameError::ResizeOutOfRange {
            width: 0,
            height: 10,
        })
    );
    assert_eq!(
        resize_frame(10, 0),
        Err(FrameError::ResizeOutOfRange {
            width: 10,
            height: 0,
        })
    );
    assert_eq!(
        resize_frame(MAX_RESIZE_WIDTH + 1, 10),
        Err(FrameError::ResizeOutOfRange {
            width: MAX_RESIZE_WIDTH + 1,
            height: 10,
        })
    );
    assert_eq!(
        resize_frame(10, MAX_RESIZE_HEIGHT + 1),
        Err(FrameError::ResizeOutOfRange {
            width: 10,
            height: MAX_RESIZE_HEIGHT + 1,
        })
    );
    Ok(())
}
