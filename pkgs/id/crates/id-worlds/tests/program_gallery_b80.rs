#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_gallery::{Gallery, MAX_QUERY_BYTES, SearchError, SearchQuery};
use id_worlds::program_registry::{AdmitAll, ListQuery, Registry, sign_unpublish};

fn make_bundle(author: &SigningKey, name: &'static str, version: u64, payload: &[u8]) -> Vec<u8> {
    export(
        payload.to_vec(),
        ProgramSpec {
            name,
            version,
            licence: Some("MIT"),
            description: Some("searchable test app"),
            categories: &["tools"],
            http_fetch_sources: &[],
            level: None,
        },
        author,
    )
    .unwrap()
    .to_bytes()
}

#[test]
fn gallery_publish_search_and_unpublish() {
    let author = SigningKey::from_bytes(&[24_u8; 32]);
    let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
    assert!(gallery.index().is_empty());

    let raw = make_bundle(&author, "clock-tool", 1, b"\0asm\x01\0\0\0 clock");
    let rec = gallery.publish(&raw).unwrap();
    let manifest = rec.verify().unwrap();
    assert!(gallery.lists(&manifest.content_hash));
    assert_eq!(gallery.index().len(), 1);

    let hits = gallery
        .search(&SearchQuery {
            text: "clock".to_owned(),
            category: Some("tools".to_owned()),
            limit: Some(10),
        })
        .unwrap();
    assert_eq!(hits.len(), 1);

    let page = gallery.author_page(&manifest.author).unwrap();
    assert_eq!(page.records.len(), 1);
    assert_eq!(
        gallery
            .list(&ListQuery {
                author: None,
                name: None
            })
            .len(),
        1
    );

    let sig = sign_unpublish(&manifest.content_hash, &author);
    gallery.unpublish(&manifest.content_hash, &sig).unwrap();
    assert!(!gallery.lists(&manifest.content_hash));
    assert!(gallery.index().is_empty());
}

#[test]
fn gallery_rejects_oversized_search_query() {
    let gallery = Gallery::new(Registry::in_memory(AdmitAll));
    let long_q = "a".repeat(MAX_QUERY_BYTES + 1);
    let err = gallery
        .search(&SearchQuery {
            text: long_q,
            category: None,
            limit: None,
        })
        .unwrap_err();
    assert!(matches!(err, SearchError::QueryTooLong(_)));
}
