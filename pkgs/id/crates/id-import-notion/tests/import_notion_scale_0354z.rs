//! Scale and edge-case regression tests for `id-import-notion` content and comment helpers.

use id_import_notion::comments::CommentsCoverage;
use id_import_notion::content::{
    BlockClass, ReferenceSurface, SpanLink, classify_block, extract_notion_link, normalize_uuid,
};

#[test]
fn classify_block_is_deterministic_across_known_and_unknown_types() {
    let clean_types = [
        "paragraph",
        "heading_1",
        "heading_2",
        "heading_3",
        "bulleted_list_item",
        "numbered_list_item",
        "to_do",
        "quote",
        "code",
        "divider",
    ];
    for block_type in clean_types {
        assert_eq!(
            classify_block(block_type),
            BlockClass::Clean,
            "expected {block_type} to classify as Clean"
        );
    }

    // Unknown or future Notion block types must never panic and must not silently classify as Clean.
    for idx in 0..64usize {
        let synthetic = format!("future_notion_widget_{idx:02}");
        let class = classify_block(&synthetic);
        assert_ne!(class, BlockClass::Clean);
    }
}

#[test]
fn normalize_uuid_and_extract_notion_link_handle_bulk_variants() {
    let expected = "12345678-90ab-cdef-1234-567890abcdef";
    let variants = [
        "1234567890abcdef1234567890abcdef",
        "12345678-90AB-CDEF-1234-567890ABCDEF",
        "12345678-90ab-cdef-1234-567890abcdef",
    ];
    for raw in variants {
        assert_eq!(normalize_uuid(raw), expected);
    }

    let page_url = "https://www.notion.so/workspace/Scale-Spec-1234567890abcdef1234567890abcdef";
    assert_eq!(
        extract_notion_link(page_url),
        Some((expected.to_owned(), None))
    );

    let block_url = "https://www.notion.so/1234567890abcdef1234567890abcdef#abcdef0123456789abcdef0123456789";
    assert_eq!(
        extract_notion_link(block_url),
        Some((
            expected.to_owned(),
            Some("abcdef01-2345-6789-abcd-ef0123456789".to_owned())
        ))
    );

    // Non-Notion URLs must cleanly return None.
    for external in [
        "https://example.com/docs/1234567890abcdef1234567890abcdef",
        "https://github.com/developing-today/code",
        "not-a-url",
    ] {
        assert_eq!(extract_notion_link(external), None);
    }
}

#[test]
fn span_link_and_comments_coverage_roundtrip_via_serde_json()
-> Result<(), Box<dyn std::error::Error>> {
    let link = SpanLink::Note {
        note_id: "12345678-90ab-cdef-1234-567890abcdef".to_owned(),
        block_id: Some("abcdef01-2345-6789-abcd-ef0123456789".to_owned()),
    };
    let encoded_link = serde_json::to_string(&link)?;
    let decoded_link: SpanLink = serde_json::from_str(&encoded_link)?;
    assert_eq!(decoded_link, link);

    for surface in [ReferenceSurface::InlineLink, ReferenceSurface::Mention] {
        let s = serde_json::to_string(&surface)?;
        let back: ReferenceSurface = serde_json::from_str(&s)?;
        assert_eq!(back, surface);
    }

    for cov in [CommentsCoverage::Covered, CommentsCoverage::Unavailable] {
        let s = serde_json::to_string(&cov)?;
        let back: CommentsCoverage = serde_json::from_str(&s)?;
        assert_eq!(back, cov);
    }
    Ok(())
}
