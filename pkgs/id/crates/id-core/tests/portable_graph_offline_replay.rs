//! Defensive offline-replay verification tests for `id_core::portable_graph`.
//!
//! Threat model (Refs #29637):
//! - Canonical JSON encoding and content-ID extraction must reject non-canonical
//!   IDs (uppercase hex, wrong prefix, wrong length) and produce identical bytes
//!   regardless of map key insertion order.
//! - Pack inventory verification must reject descriptor-digest mismatches,
//!   conflicting file sizes for the same payload hash, dangling links, and
//!   unresolved property subjects.
//! - Strict wire schema validation must reject non-canonical undirected links,
//!   unsorted/duplicate/oversized source lists, invalid formats, unsafe integer
//!   values, and full packs exceeding `MAX_PACK`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::portable_graph::{
    MAGIC, MAGIC_V2, MAX_PACK, MAX_PAYLOAD, Objects, canonical, cid, digest, file, header,
    inventory, link, property, reference_pack, validate,
};
use serde_json::json;

#[test]
fn canonical_json_and_digest_reject_noncanonical_content_ids() {
    let a = json!({"b": 1, "a": {"y": true, "x": "ok"}});
    let b = json!({"a": {"x": "ok", "y": true}, "b": 1});
    assert_eq!(canonical(&a).unwrap(), canonical(&b).unwrap());

    let valid = cid(b"payload");
    assert_eq!(digest(&valid).unwrap().len(), 64);

    // Uppercase hex, truncated hex, and foreign prefixes must be refused.
    assert!(digest(&valid.to_uppercase()).is_err());
    assert!(digest(&valid[..valid.len() - 1]).is_err());
    assert!(digest(&format!("sha256:{}", digest(&valid).unwrap())).is_err());
}

#[test]
fn inventory_rejects_tampered_descriptor_id_and_conflicting_file_sizes() {
    let payload_hash = cid(b"hello");
    let f1 = file(&payload_hash, 5, "first", &[], "text").unwrap();
    let f1_id = validate(&f1).unwrap();

    // Tampered key mapping (wrong descriptor digest).
    let mut bad_key = Objects::new();
    bad_key.insert(cid(b"wrong-descriptor"), f1.clone());
    assert!(inventory(&bad_key).is_err());

    // Two distinct file descriptors sharing `payload_hash` with conflicting sizes.
    let f2 = file(&payload_hash, 6, "second", &[], "text").unwrap();
    let f2_id = validate(&f2).unwrap();
    let mut conflicting = Objects::new();
    conflicting.insert(f1_id, f1);
    conflicting.insert(f2_id, f2);
    assert!(inventory(&conflicting).is_err());
}

#[test]
fn inventory_rejects_dangling_links_and_unresolved_property_subjects() {
    let h1 = cid(b"doc-1");
    let f1 = file(&h1, 5, "doc-1", &[], "text").unwrap();
    let f1_id = validate(&f1).unwrap();
    let missing_id = cid(b"missing-node");

    let dangling_link = link(&f1_id, "cites", &missing_id, "", false).unwrap();
    let link_id = validate(&dangling_link).unwrap();
    let mut objs = Objects::new();
    objs.insert(f1_id.clone(), f1.clone());
    objs.insert(link_id, dangling_link);
    assert!(inventory(&objs).is_err());

    let dangling_prop = property(&missing_id, "status", &json!("draft")).unwrap();
    let prop_id = validate(&dangling_prop).unwrap();
    let mut objs2 = Objects::new();
    objs2.insert(f1_id, f1);
    objs2.insert(prop_id, dangling_prop);
    assert!(inventory(&objs2).is_err());
}

#[test]
fn undirected_link_canonicalization_and_strict_schema_rejections() {
    let id_a = cid(b"alpha");
    let id_b = cid(b"beta");
    let (lo, hi) = if id_a <= id_b {
        (id_a.clone(), id_b.clone())
    } else {
        (id_b.clone(), id_a.clone())
    };

    // Constructor canonicalizes undirected endpoints regardless of argument order.
    let u1 = link(&hi, "peer", &lo, "note", true).unwrap();
    let u2 = link(&lo, "peer", &hi, "note", true).unwrap();
    assert_eq!(u1, u2);
    assert_eq!(validate(&u1).unwrap(), validate(&u2).unwrap());

    // Raw non-canonical undirected link (from > to) is rejected.
    let non_canonical = json!({
        "kind": "link",
        "from": hi,
        "relation": "peer",
        "to": lo,
        "note": "",
        "undirected": true
    });
    assert!(validate(&non_canonical).is_err());

    // `undirected: false` is rejected (directed links must omit the field).
    let explicit_false = json!({
        "kind": "link",
        "from": lo,
        "relation": "peer",
        "to": hi,
        "note": "",
        "undirected": false
    });
    assert!(validate(&explicit_false).is_err());

    // Unsorted/duplicate sources, unknown format, and size > MAX_PAYLOAD fail validate.
    let h = cid(b"blob");
    let unsorted_sources = json!({
        "kind": "file",
        "hash": h,
        "size": 10,
        "label": "ok",
        "sources": ["b", "a"],
        "format": "bytes"
    });
    assert!(validate(&unsorted_sources).is_err());

    let dup_sources = json!({
        "kind": "file",
        "hash": h,
        "size": 10,
        "label": "ok",
        "sources": ["a", "a"],
        "format": "bytes"
    });
    assert!(validate(&dup_sources).is_err());

    assert!(file(&h, 10, "ok", &[], "exe").is_err());
    assert!(file(&h, MAX_PAYLOAD + 1, "too-big", &[], "bytes").is_err());
}

#[test]
fn header_selects_v1_vs_v2_magic_and_enforces_full_pack_limit() {
    let h1 = cid(b"a");
    let h2 = cid(b"b");
    let f1 = file(&h1, 100, "a", &[], "bytes").unwrap();
    let f2 = file(&h2, 200, "b", &[], "bytes").unwrap();
    let f1_id = validate(&f1).unwrap();
    let f2_id = validate(&f2).unwrap();
    let dir = link(&f1_id, "ref", &f2_id, "", false).unwrap();
    let dir_id = validate(&dir).unwrap();

    let mut v1_objs = Objects::new();
    v1_objs.insert(f1_id.clone(), f1);
    v1_objs.insert(f2_id, f2);
    v1_objs.insert(dir_id, dir);

    let v1_hdr = header(&v1_objs, true).unwrap();
    assert!(v1_hdr.starts_with(MAGIC));

    // Adding a property upgrades the pack signature to MAGIC_V2.
    let prop = property(&f1_id, "reviewed", &json!(true)).unwrap();
    let prop_id = validate(&prop).unwrap();
    v1_objs.insert(prop_id, prop);
    let v2_hdr = header(&v1_objs, true).unwrap();
    assert!(v2_hdr.starts_with(MAGIC_V2));

    // A file past MAX_PACK (but <= MAX_PAYLOAD) is allowed in reference_pack, rejected in full pack.
    let huge_hash = cid(b"huge");
    let huge_file = file(&huge_hash, MAX_PACK + 1, "huge", &[], "bytes").unwrap();
    let huge_id = validate(&huge_file).unwrap();
    let mut huge_objs = Objects::new();
    huge_objs.insert(huge_id, huge_file);
    assert!(reference_pack(&huge_objs).is_ok());
    assert!(header(&huge_objs, true).is_err());
}

#[test]
fn property_value_bounds_reject_unsafe_integers_and_oversized_strings() {
    let subject = cid(b"subject");

    assert!(property(&subject, "flag", &json!(false)).is_ok());
    assert!(property(&subject, "safe_pos", &json!((1_i64 << 53) - 1)).is_ok());
    assert!(property(&subject, "safe_neg", &json!(-((1_i64 << 53) - 1))).is_ok());
    assert!(property(&subject, "max_str", &json!("a".repeat(4096))).is_ok());

    // Unsafe integer (>= 2^53), oversized string (> 4096), and non-scalar values fail.
    assert!(property(&subject, "unsafe_int", &json!(1_i64 << 53)).is_err());
    assert!(property(&subject, "too_long", &json!("a".repeat(4097))).is_err());
    assert!(property(&subject, "nested", &json!({"k": "v"})).is_err());
    assert!(property(&subject, "arr", &json!([1, 2])).is_err());
}
