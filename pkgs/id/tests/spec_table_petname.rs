#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test table: `petname` normalization, confusable skeletons,
//! store conflict guards, persistence, and contact labeling (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/petname.rs`:
//! - `normalize_name` trims whitespace, allows 1..=64 chars, and rejects empty,
//!   over-64-char, control-character, and format-character names.
//! - `fold` strips format chars and lowercases; `skeleton` applies UTS #39 plus
//!   ASCII look-alike folding (`0->o`, `1/|/i->l`, `3->e`, `5/$->s`, `8->b`, `@->a`,
//!   `rn->m`, `vv->w`).
//! - `Petnames` rejects fold or skeleton collisions against other contacts' petnames
//!   or alleged names, allows updating the same account, persists via `Petnames::open`,
//!   and fails `rename`/`remove` when no petname exists.
//! - `fingerprint` takes the first 6 characters; `labels` assigns `Petname`,
//!   `SharedPetname` on skeleton collisions, or `Alleged` when unnamed.

use id_core::petname::{
    Contact, Label, Petnames, fingerprint, fold, labels, normalize_name, skeleton,
};
use tempfile::tempdir;

#[test]
fn spec_table_petname_normalize_fold_and_skeleton() {
    assert_eq!(normalize_name("  Alice  ").unwrap(), "Alice");
    assert_eq!(normalize_name(&"a".repeat(64)).unwrap().len(), 64);

    assert!(normalize_name("").is_err());
    assert!(normalize_name("   \t  ").is_err());
    assert!(normalize_name(&"a".repeat(65)).is_err());
    assert!(normalize_name("ali\nce").is_err());
    assert!(normalize_name("ali\u{200B}ce").is_err());
    assert!(normalize_name("ali\u{202E}ce").is_err());

    assert_eq!(fold("Al\u{200B}IcE"), "alice");

    // ASCII look-alike skeleton table
    assert_eq!(skeleton("PayPal"), skeleton("PayPa1"));
    assert_eq!(skeleton("PayPal"), skeleton("PayPa|"));
    assert_eq!(skeleton("rn"), skeleton("m"));
    assert_eq!(skeleton("vv"), skeleton("w"));
    assert_eq!(skeleton("B0b"), skeleton("8ob"));
    assert_eq!(skeleton("S3cret@"), skeleton("$ecreta"));
}

#[test]
fn spec_table_petname_store_lifecycle_conflicts_and_persistence() {
    let dir = tempdir().unwrap();
    let store_path = dir.path().join("petnames.jsonl");

    let mut store = Petnames::open(&store_path).unwrap();
    let no_alleged: [(&str, &str); 0] = [];

    store.set("owner1", "acct-a", "Alice", no_alleged).unwrap();
    assert_eq!(store.get("owner1", "acct-a"), Some("Alice"));
    assert_eq!(store.get("owner2", "acct-a"), None);

    // Exact case-folded conflict rejected for another account
    assert!(store.set("owner1", "acct-b", "alice", no_alleged).is_err());

    // Look-alike skeleton conflict rejected for another account
    assert!(store.set("owner1", "acct-b", "A1ice", no_alleged).is_err());

    // Conflict against another contact's alleged name rejected
    assert!(
        store
            .set("owner1", "acct-b", "Bob", [("acct-c", "80b")])
            .is_err()
    );

    // Updating the same account succeeds
    store
        .rename("owner1", "acct-a", "Alicia", no_alleged)
        .unwrap();
    assert_eq!(store.get("owner1", "acct-a"), Some("Alicia"));

    // Rename or remove on absent account fails
    assert!(
        store
            .rename("owner1", "missing", "Carol", no_alleged)
            .is_err()
    );
    assert!(store.remove("owner1", "missing").is_err());

    // Add second contact, remove first, and verify persistence across reopen
    store.set("owner1", "acct-b", "Bob", no_alleged).unwrap();
    store.remove("owner1", "acct-a").unwrap();
    assert_eq!(store.get("owner1", "acct-a"), None);

    let reopened = Petnames::open(&store_path).unwrap();
    assert_eq!(reopened.get("owner1", "acct-a"), None);
    assert_eq!(reopened.get("owner1", "acct-b"), Some("Bob"));
    let items: Vec<_> = reopened.of_owner("owner1").collect();
    assert_eq!(items, vec![("acct-b", "Bob")]);
}

#[test]
fn spec_table_petname_fingerprint_and_labels() {
    assert_eq!(fingerprint("abcdef123456"), "abcdef");
    assert_eq!(fingerprint("abc"), "abc");

    let contacts = [
        Contact {
            id: "111111aaaa",
            alleged: "alice-self",
            petname: Some("Alice"),
        },
        Contact {
            id: "222222bbbb",
            alleged: "lookalike",
            petname: Some("A1ice"),
        },
        Contact {
            id: "333333cccc",
            alleged: "bob-self",
            petname: Some("Bob"),
        },
        Contact {
            id: "444444dddd",
            alleged: "Carol",
            petname: None,
        },
    ];

    let out = labels(&contacts);
    assert_eq!(
        out,
        vec![
            Label::SharedPetname {
                name: "Alice".to_owned(),
                fingerprint: "111111".to_owned(),
            },
            Label::SharedPetname {
                name: "A1ice".to_owned(),
                fingerprint: "222222".to_owned(),
            },
            Label::Petname("Bob".to_owned()),
            Label::Alleged {
                name: "Carol".to_owned(),
                fingerprint: "444444".to_owned(),
            },
        ]
    );
    assert_eq!(out[0].text(), "Alice 111111");
    assert_eq!(out[2].text(), "Bob");
    assert_eq!(out[3].text(), "Carol (unverified 444444)");
}
