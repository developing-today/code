#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::chat_anchor::LinkState;
use id_worlds::chat_anchor_render::render_anchor_header;

#[test]
fn renders_anchor_states_fragments_and_sanitizes_control_chars() {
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
        Some("Design\nDoc"),
        Some("§2"),
        Some("pa1:sec2"),
    )
    .unwrap();
    assert_eq!(
        current,
        "anchored: [Design Doc §2](id://obj-1#pa1:sec2) (about)"
    );

    let disputed =
        render_anchor_header("obj-2", "talk-for", LinkState::Disputed, None, None, None).unwrap();
    assert_eq!(disputed, "anchored: id://obj-2 (talk-for) [disputed]");

    let tombstoned = render_anchor_header(
        "obj-3",
        "about",
        LinkState::Tombstoned,
        Some("Secret"),
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        tombstoned,
        "anchored: [deleted](id://obj-3) (about) [tombstoned]"
    );
}
