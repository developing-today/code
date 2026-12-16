use idp_provider::websocket_frame_lint::{
    WsFrame, WsPolicy, WsRule, check_origin, expected_accept, lint_frames, verify_accept,
};

fn policy() -> WsPolicy {
    WsPolicy {
        max_message_bytes: 1024,
        origin_allowlist: vec!["https://app.example".to_string()],
    }
}

fn frame(opcode: u8, masked: bool, from_client: bool, len: u64, fin: bool) -> WsFrame {
    WsFrame {
        from_client,
        fin,
        opcode,
        masked,
        rsv_set: false,
        payload_len: len,
    }
}

#[test]
fn rfc6455_accept_vector() {
    assert_eq!(
        expected_accept("dGhlIHNhbXBsZSBub25jZQ=="),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
    assert!(verify_accept(
        "dGhlIHNhbXBsZSBub25jZQ==",
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    ));
    assert!(!verify_accept("dGhlIHNhbXBsZSBub25jZQ==", "wrong"));
}

#[test]
fn unmasked_client_frame_closes_1002() {
    let got = lint_frames(&policy(), &[frame(1, false, true, 5, true)]);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].rule, WsRule::UnmaskedClientFrame);
    assert_eq!(got[0].close_code, 1002);
}

#[test]
fn masked_server_frame_and_rsv_rejected() {
    let mut f = frame(1, true, false, 5, true);
    let got = lint_frames(&policy(), &[f.clone()]);
    assert_eq!(got[0].rule, WsRule::MaskedServerFrame);
    f.rsv_set = true;
    f.masked = false;
    let got = lint_frames(&policy(), &[f]);
    assert_eq!(got[0].rule, WsRule::RsvBitsSet);
}

#[test]
fn origin_allowlist_enforced() {
    assert!(check_origin(&policy(), Some("https://app.example")).is_empty());
    let got = check_origin(&policy(), Some("https://evil.example"));
    assert_eq!(got[0].rule, WsRule::UntrustedOrigin);
    let got = check_origin(&policy(), None);
    assert_eq!(got[0].rule, WsRule::UntrustedOrigin);
}

#[test]
fn oversized_and_fragmented_messages_close_1009() {
    let got = lint_frames(&policy(), &[frame(2, true, true, 2048, true)]);
    assert_eq!(got[0].rule, WsRule::MessageTooLarge);
    assert_eq!(got[0].close_code, 1009);
    // Fragmented: 600 + 600 across continuation exceeds the cap.
    let got = lint_frames(
        &policy(),
        &[
            frame(2, true, true, 600, false),
            frame(0, true, true, 600, true),
        ],
    );
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].rule, WsRule::MessageTooLarge);
}

#[test]
fn control_frames_must_be_small_and_whole() {
    let got = lint_frames(&policy(), &[frame(9, true, true, 126, true)]);
    assert_eq!(got[0].rule, WsRule::MalformedControlFrame);
    // A normal ping/pong pair is clean.
    let ok = lint_frames(
        &policy(),
        &[
            frame(9, true, true, 4, true),
            frame(10, false, false, 4, true),
        ],
    );
    assert!(ok.is_empty(), "{ok:?}");
}
