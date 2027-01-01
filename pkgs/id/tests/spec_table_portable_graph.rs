//! Spec-derived table tests for `id_core::portable_graph`.
//!
//! Covers `PREFIX`, `MAGIC`, `MAGIC_V2`, `canonical`, `cid`, `digest`, `file`,
//! `link`, `property`, `validate`, `inventory`, `header`, and `reference_pack`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_core::portable_graph::{
    MAGIC, MAGIC_V2, Objects, PREFIX, canonical, cid, digest, file, header, inventory, link,
    property, reference_pack, validate,
};
use serde_json::json;

#[test]
fn constants_cid_and_digest_validation_table() {
    assert_eq!(PREFIX, "content/raw-blake3-256.");
    assert_eq!(MAGIC, b"id.graph-pack/v1\n");
    assert_eq!(MAGIC_V2, b"id.graph-pack/v2\n");

    let id = cid(b"hello portable graph");
    assert!(id.starts_with(PREFIX));
    let hex = digest(&id).expect("valid cid digest");
    assert_eq!(hex.len(), 64);

    // Invalid CIDs fail closed.
    for bad in [
        "",
        "wrong/prefix.00",
        "content/raw-blake3-256.short",
        "content/raw-blake3-256.ZZZZ",
    ] {
        assert!(digest(bad).is_err(), "expected error for {bad:?}");
    }

    // Canonical JSON sorts object keys deterministically.
    let c1 = canonical(&json!({"b": 2, "a": 1})).expect("canonical 1");
    let c2 = canonical(&json!({"a": 1, "b": 2})).expect("canonical 2");
    assert_eq!(c1, c2);
}

#[test]
fn file_link_property_inventory_and_reference_pack_roundtrip() {
    // file() requires canonical raw-BLAKE3 CIDs on main, not bare hex.
    let hash_a = cid(b"alpha file contents");
    let hash_b = cid(b"beta file contents");

    // Sources are sorted and deduplicated canonically.
    let f1 = file(
        &hash_a,
        128,
        "alpha.txt",
        &[
            "https://b.example/a".to_owned(),
            "https://a.example/a".to_owned(),
            "https://a.example/a".to_owned(),
        ],
        "text",
    )
    .expect("valid file 1");
    assert_eq!(
        f1["sources"],
        json!(["https://a.example/a", "https://b.example/a"])
    );
    let id1 = validate(&f1).expect("validate f1");

    let f2 = file(&hash_b, 256, "beta.txt", &[], "text").expect("valid file 2");
    let id2 = validate(&f2).expect("validate f2");

    // Undirected link canonicalizes endpoint order when from > to.
    let l_ab = link(&id1, "relates", &id2, "note", true).expect("undirected ab");
    let l_ba = link(&id2, "relates", &id1, "note", true).expect("undirected ba");
    assert_eq!(
        validate(&l_ab).expect("id ab"),
        validate(&l_ba).expect("id ba")
    );
    let link_id = validate(&l_ab).expect("link id");

    let prop = property(&id1, "tag", &json!("spec")).expect("valid property");
    let prop_id = validate(&prop).expect("prop id");

    let mut objects: Objects = BTreeMap::new();
    objects.insert(id1, f1);
    objects.insert(id2, f2);
    objects.insert(link_id, l_ab);
    objects.insert(prop_id, prop);

    let inv = inventory(&objects).expect("valid inventory");
    assert_eq!(inv.get(&hash_a), Some(&128));
    assert_eq!(inv.get(&hash_b), Some(&256));

    let hdr = header(&objects, false).expect("reference header");
    assert!(!hdr.is_empty());

    let pack = reference_pack(&objects).expect("reference pack");
    // The set contains a property and an undirected link, so main's
    // header() emits the V2 magic (portable_graph.rs:228-231).
    assert!(pack.starts_with(MAGIC_V2));
}
