#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_uri_v2::{ByteRange, IdUriV2};

#[test]
fn canonical_v2_uris_roundtrip_through_display() {
    let cases = [
        "id://node.example",
        "id://node.example/objects/abc123",
        "id://node.example/objects/abc123/bytes/0-0",
        "id://node.example/objects/abc123/bytes/0-9?view=raw#sec1",
        "id://peer1/a/b/c?flag&k=v#frag",
    ];

    for raw in cases {
        let parsed = IdUriV2::parse(raw).unwrap();
        assert_eq!(parsed.to_string(), raw);
        let reparsed = IdUriV2::parse(&parsed.to_string()).unwrap();
        assert_eq!(reparsed, parsed);
    }
}

#[test]
fn parsed_fields_populate_segments_range_query_and_fragment() {
    let uri = IdUriV2::parse("id://node.example/ns/item/bytes/10-20?mode=full#top").unwrap();
    assert_eq!(uri.authority, "node.example");
    assert_eq!(uri.segments, vec!["ns", "item"]);
    assert_eq!(uri.byte_range, Some(ByteRange { start: 10, end: 20 }));
    assert_eq!(uri.query, vec![("mode".to_owned(), "full".to_owned())]);
    assert_eq!(uri.fragment.as_deref(), Some("top"));
}
