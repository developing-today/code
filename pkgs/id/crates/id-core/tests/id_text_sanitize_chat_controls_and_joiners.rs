#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::text::sanitize_chat;

#[test]
fn sanitize_chat_strips_controls_and_bidi_overrides_but_keeps_joiners() {
    let raw = "  \u{0000}\u{0007}hi\n\t\u{200c}\u{200d}there\u{202e}\u{2066}  ";
    assert_eq!(sanitize_chat(raw), "hi\n\t\u{200c}\u{200d}there");

    assert_eq!(sanitize_chat("   \n\t  "), "");
    assert_eq!(sanitize_chat("plain ascii 123"), "plain ascii 123");
}
