#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::protocol::{
    MAX_META_STREAMS_PER_CONNECTION, MAX_REQUEST_BYTES, META_ALPN, META_PROTOCOL_DOMAIN, MatchKind,
    MetaResponse, WireTag, decode_meta_exact, match_kind,
};

#[test]
fn protocol_constants_match_kind_and_wire_tag() {
    assert!(!META_PROTOCOL_DOMAIN.is_empty());
    assert!(!META_ALPN.is_empty());
    assert!(MAX_META_STREAMS_PER_CONNECTION > 0);
    assert!(MAX_REQUEST_BYTES > 0);

    assert_eq!(match_kind("config", "config"), Some(MatchKind::Exact));
    assert_eq!(match_kind("config.toml", "config"), Some(MatchKind::Prefix));
    assert_eq!(
        match_kind("my-config.toml", "config"),
        Some(MatchKind::Contains)
    );
    assert!(match_kind("readme.md", "config").is_none());
    assert!(MatchKind::Exact < MatchKind::Prefix);
    assert!(MatchKind::Prefix < MatchKind::Contains);

    let tag = WireTag::from_strs("doc.md", "kind", Some("note"));
    assert_eq!(tag.subject, b"doc.md");
    assert_eq!(tag.key, b"kind");
    assert_eq!(tag.value.as_deref(), Some(b"note".as_slice()));
}

#[test]
fn decode_meta_exact_accepts_exact_frame_and_rejects_trailing_bytes() {
    let resp = MetaResponse::Delete { success: true };
    let mut bytes = postcard::to_allocvec(&resp).unwrap();
    let decoded: MetaResponse = decode_meta_exact(&bytes).unwrap();
    assert!(matches!(decoded, MetaResponse::Delete { success: true }));

    bytes.push(0x00);
    assert!(decode_meta_exact::<MetaResponse>(&bytes).is_err());
}
