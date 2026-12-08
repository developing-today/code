#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::navigation_wire::{
    WireBound, WireErrorCode, WireItem, WireNodeOut, WireResponse, WireStep, WireTruncation,
    render_text,
};

#[test]
fn render_text_formats_pages_paths_and_errors_deterministically() {
    let empty_page = WireResponse::Page {
        items: Vec::new(),
        next: None,
        truncated: None,
    };
    assert_eq!(render_text(&empty_page), "(no results)");

    let rich_page = WireResponse::Page {
        items: vec![
            WireItem::Step(WireStep {
                edge: "references".to_owned(),
                from: "n1".to_owned(),
                to: "n2".to_owned(),
                created_at: 42,
                part_anchor: None,
                disputed: false,
                node: WireNodeOut {
                    id: "n2".to_owned(),
                    kind: "note".to_owned(),
                    created_at: 2,
                    disputed: false,
                },
            }),
            WireItem::Node(WireNodeOut {
                id: "t1".to_owned(),
                kind: "chat-thread".to_owned(),
                created_at: 99,
                disputed: false,
            }),
        ],
        next: Some("CUR123".to_owned()),
        truncated: Some(WireTruncation {
            bound: WireBound::FanOut,
            limit: 10,
        }),
    };
    let text = render_text(&rich_page);
    assert!(text.contains("n1 --references--> n2  [note n2 @42]"));
    assert!(text.contains("chat-thread t1 @99"));
    assert!(text.contains("truncated: fan-out bound at 10"));
    assert!(text.contains("next: CUR123"));

    assert_eq!(
        render_text(&WireResponse::Path {
            steps: Some(Vec::new()),
            truncated: None,
        }),
        "(same node)"
    );
    assert_eq!(
        render_text(&WireResponse::Path {
            steps: None,
            truncated: Some(WireTruncation {
                bound: WireBound::Depth,
                limit: 3,
            }),
        }),
        "(no path)\ntruncated: depth bound at 3"
    );

    for (code, expected) in [
        (WireErrorCode::NotFound, "error (not-found): msg"),
        (WireErrorCode::InvalidCursor, "error (invalid-cursor): msg"),
        (WireErrorCode::CursorExpired, "error (cursor-expired): msg"),
        (WireErrorCode::BadRequest, "error (bad-request): msg"),
    ] {
        assert_eq!(
            render_text(&WireResponse::Error {
                code,
                message: "msg".to_owned(),
            }),
            expected
        );
    }
}
