#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_native_shell::{
    CONTRACT_NAME, CONTRACT_VERSION, MAX_PASTE_BYTES, SessionView, ShellConfig, join_frame,
    join_frame_with_module_identity,
};

#[test]
fn shell_constants_config_and_join_frames_match_contract() {
    assert_eq!(CONTRACT_NAME, "shell");
    assert_eq!(CONTRACT_VERSION, 1);
    assert_eq!(MAX_PASTE_BYTES, 4096);

    let cfg = ShellConfig::new("world-demo");
    assert_eq!(cfg.world, "world-demo");

    let join = join_frame("cap-1", Some(12));
    assert_eq!(join["type"], "join");
    assert_eq!(join["capability"], "cap-1");
    assert_eq!(join["after"], 12);

    let verified = join_frame_with_module_identity("cap-1", None, "hash-123", None);
    assert_eq!(verified["type"], "join");
    assert_eq!(verified["expected_module_hash"], "hash-123");

    let view = SessionView {
        sequence: 3,
        data: "hello world".to_owned(),
        surface: None,
    };
    assert_eq!(view.text_projection(), "hello world");
}
