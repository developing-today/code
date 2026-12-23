#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_tui_shell::frames::{
    FrameError, MAX_CAPABILITY_BYTES, MAX_PASTE_BYTES, MAX_RESUME_TOKEN_BYTES, ModuleIdentity, join,
};

#[test]
fn frame_limits_and_module_identity_are_well_defined() {
    assert_eq!(MAX_PASTE_BYTES, 4096);
    assert_eq!(MAX_CAPABILITY_BYTES, 256);
    assert_eq!(MAX_RESUME_TOKEN_BYTES, 64);

    let ident = ModuleIdentity::module("abc123");
    assert_eq!(ident.module_hash, "abc123");
    assert!(ident.release_identity.is_none());
}

#[test]
fn join_validates_capability_and_resume_token_bounds() {
    let frame = join("cap-ok", Some(7), Some("tok-1")).unwrap();
    assert_eq!(frame["type"], "join");
    assert_eq!(frame["capability"], "cap-ok");

    let huge_cap = "x".repeat(MAX_CAPABILITY_BYTES + 1);
    assert!(matches!(
        join(&huge_cap, None, None),
        Err(FrameError::OutOfContract(_))
    ));

    let huge_tok = "t".repeat(MAX_RESUME_TOKEN_BYTES + 1);
    assert!(matches!(
        join("cap-ok", None, Some(&huge_tok)),
        Err(FrameError::OutOfContract(_))
    ));
}
