#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_gallery::{Gallery, SearchQuery};
use id_worlds::program_registry::{AdmitAll, ListQuery, Registry, sign_unpublish};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn gallery_publish_search_fetch_and_unpublish() {
    let author = key(5);
    let bundle = export(
        b"\0asm\x01\0\0\0gallery-item".to_vec(),
        ProgramSpec {
            name: "starfield",
            version: 1,
            licence: Some("MIT"),
            description: Some("Interactive starfield demo"),
            categories: &["visual"],
            http_fetch_sources: &[],
            level: None,
        },
        &author,
    )
    .unwrap();
    let bytes = bundle.to_bytes();

    let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
    let record = gallery.publish(&bytes).unwrap();
    let hash = bundle.identity().content_hash;

    assert!(gallery.lists(&hash));
    assert_eq!(gallery.fetch(&hash).unwrap(), bytes);
    assert_eq!(gallery.list(&ListQuery::default()).len(), 1);

    let hits = gallery
        .search(&SearchQuery {
            text: "starfield".to_owned(),
            category: Some("visual".to_owned()),
            limit: Some(10),
        })
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0], record);

    let sig = sign_unpublish(&hash, &author);
    gallery.unpublish(&hash, &sig).unwrap();
    assert!(!gallery.lists(&hash));
}
