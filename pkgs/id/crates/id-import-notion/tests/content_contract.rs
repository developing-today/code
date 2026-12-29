#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_notion::content::{
    BlockClass, Externalised, MissingFile, ReferenceSurface, RichSpan, SpanLink, TypedReference,
    classify_block,
};

#[test]
fn classify_block_covers_clean_degraded_and_unknown_future_types() {
    for clean in [
        "paragraph",
        "heading_1",
        "bulleted_list_item",
        "to_do",
        "code",
        "child_page",
        "child_database",
    ] {
        assert_eq!(classify_block(clean), BlockClass::Clean, "{clean}");
    }
    for degraded in ["toggle", "callout", "table", "equation", "synced_block"] {
        assert_eq!(classify_block(degraded), BlockClass::Degraded, "{degraded}");
    }
    assert_eq!(
        classify_block("future_ai_canvas_v9"),
        BlockClass::Unsupported
    );
}

#[test]
fn rich_span_and_reference_types_roundtrip_json() {
    let span = RichSpan {
        text: "Spec".to_owned(),
        bold: true,
        italic: false,
        strikethrough: false,
        underline: false,
        code: false,
        link: Some(SpanLink::Note {
            note_id: "note-42".to_owned(),
            block_id: Some("blk-7".to_owned()),
        }),
    };
    let encoded = serde_json::to_string(&span).unwrap();
    let decoded: RichSpan = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, span);

    let tref = TypedReference {
        from_block_id: "b-1".to_owned(),
        target_id: "t-1".to_owned(),
        target_note_id: Some("n-1".to_owned()),
        target_block_id: None,
        surface: ReferenceSurface::InlineLink,
    };
    assert_eq!(tref.surface, ReferenceSurface::InlineLink);

    let ext = Externalised {
        from_block_id: "b-2".to_owned(),
        target_id: "t-2".to_owned(),
        surface: ReferenceSurface::Mention,
    };
    assert_eq!(ext.target_id, "t-2");

    let missing = MissingFile {
        block_id: "b-3".to_owned(),
        reason: "expired".to_owned(),
    };
    assert_eq!(missing.reason, "expired");
}
