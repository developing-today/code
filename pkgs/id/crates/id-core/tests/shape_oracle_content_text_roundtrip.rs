#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::id_shape::{ContentId, HashProfile, Id};

#[test]
fn content_id_text_roundtrips_canonically() {
    for profile in HashProfile::ALL {
        let cid = ContentId::of_bytes(profile, b"text-roundtrip").unwrap();
        let id = Id::Content(cid);
        let text = id.to_text();
        assert!(text.starts_with("content/"));
        let parsed = Id::parse_text(&text).unwrap();
        assert_eq!(parsed, id);
        assert_eq!(parsed.to_text(), text);
    }
}
