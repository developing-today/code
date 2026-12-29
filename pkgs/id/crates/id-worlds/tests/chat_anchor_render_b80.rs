//! ABI drift-audit boundary (`Refs #20792`, `Refs #20785`): this Rust
//! integration test exercises in-process `id-worlds` chat anchor rendering
//! (`pkgs/id/crates/id-worlds/src/chat_anchor_render.rs` and
//! `pkgs/id/crates/id-store/src/chat_anchor.rs`) with zero `extern "C"`,
//! `#[no_mangle]`, or `roc_fx_*` FFI exports; Roc host ABI contracts remain
//! governed by `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc`.
//!
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::chat_anchor::LinkState;
use id_worlds::chat_anchor_render::render_anchor_header;

#[test]
fn renders_anchor_headers_for_all_link_states() {
    assert_eq!(
        render_anchor_header(
            "obj-1",
            "about",
            LinkState::Unbound,
            Some("Title"),
            None,
            None
        ),
        None
    );

    let current = render_anchor_header(
        "obj-1",
        "about",
        LinkState::Current,
        Some("Line1\nLine2"),
        Some("Sec 2"),
        Some("p1"),
    )
    .unwrap();
    assert_eq!(
        current,
        "anchored: [Line1 Line2 Sec 2](id://obj-1#p1) (about)"
    );

    let unresolved =
        render_anchor_header("obj-2", "talk-for", LinkState::Disputed, None, None, None).unwrap();
    assert_eq!(unresolved, "anchored: id://obj-2 (talk-for) [disputed]");

    let tomb = render_anchor_header(
        "obj-3",
        "derived-from",
        LinkState::Tombstoned,
        Some("Ignored Title"),
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        tomb,
        "anchored: [deleted](id://obj-3) (derived-from) [tombstoned]"
    );
}
