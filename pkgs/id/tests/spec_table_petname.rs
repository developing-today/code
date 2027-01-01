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

#[test]
fn table_normalize_fold_skeleton_and_fingerprint() {
    let valid_names = [
        ("plain_ascii", "Alice", "Alice"),
        ("trimmed_spaces", "  Bob  ", "Bob"),
        ("internal_space", "Ada Lovelace", "Ada Lovelace"),
    ];
    for (case_name, raw, expected) in valid_names {
        assert_eq!(
            normalize_name(raw).unwrap(),
            expected,
            "normalize_name mismatch for {case_name}"
        );
    }

    let invalid_names = [
        ("empty", ""),
        ("whitespace_only", "   \t  "),
        ("control_char", "Al\x07ice"),
        ("escape_seq", "Al\x1bice"),
    ];
    for (case_name, raw) in invalid_names {
        assert!(
            normalize_name(raw).is_err(),
            "expected normalize_name error for {case_name}"
        );
    }

    // fold is case-insensitive; skeleton collapses look-alikes.
    assert_eq!(fold("Alice"), fold("ALICE"));
    assert_eq!(skeleton("rn"), skeleton("m"));
    assert_eq!(skeleton("Alice"), skeleton("ALICE"));

    // fingerprint returns deterministic short prefix.
    let fp = fingerprint("0123456789abcdef");
    assert!(!fp.is_empty());
    assert!(fp.len() <= 16);
    assert!("0123456789abcdef".starts_with(&fp));
    assert_eq!(fingerprint("ab"), "ab");
}
#[test]
fn table_labels_distinguish_unique_shared_and_alleged_contacts() {
    let contacts = [
        Contact {
            id: "aaaa111122223333",
            alleged: "Alice Real",
            petname: Some("Alice"),
        },
        Contact {
            id: "bbbb111122223333",
            alleged: "Bob Claim",
            petname: Some("Bob"),
        },
        Contact {
            id: "cccc111122223333",
            alleged: "Bob Twin",
            petname: Some("bob"),
        },
        Contact {
            id: "dddd111122223333",
            alleged: "Stranger",
            petname: None,
        },
    ];

    let rendered = labels(&contacts);
    assert_eq!(rendered.len(), 4);

    assert_eq!(rendered[0], Label::Petname("Alice".to_owned()));
    assert_eq!(rendered[0].text(), "Alice");

    // Case-colliding petnames both receive fingerprints as SharedPetname.
    assert_eq!(
        rendered[1],
        Label::SharedPetname {
            name: "Bob".to_owned(),
            fingerprint: fingerprint("bbbb111122223333"),
        }
    );
    assert_eq!(
        rendered[2],
        Label::SharedPetname {
            name: "bob".to_owned(),
            fingerprint: fingerprint("cccc111122223333"),
        }
    );
    assert!(
        rendered[1]
            .text()
            .contains(&fingerprint("bbbb111122223333"))
    );

    // Contact without petname renders as Alleged with unverified marker.
    assert_eq!(
        rendered[3],
        Label::Alleged {
            name: "Stranger".to_owned(),
            fingerprint: fingerprint("dddd111122223333"),
        }
    );
    assert!(rendered[3].text().contains("unverified"));
}
#[test]
fn table_petnames_store_collision_and_lifecycle() {
    let mut store = Petnames::new();
    let owner = "owner_1";
    let acc_a = "acct_a";
    let acc_b = "acct_b";
    let acc_c = "acct_c";

    // Set initial petname.
    store.set(owner, acc_a, "Alice", []).unwrap();
    assert_eq!(store.get(owner, acc_a), Some("Alice"));

    // Setting case-colliding petname for another account is refused.
    assert!(store.set(owner, acc_b, "alice", []).is_err());

    // Setting a petname that collides with another contact's alleged name is refused.
    assert!(
        store
            .set(owner, acc_b, "Charlie", [(acc_c, "charlie")])
            .is_err()
    );

    // Setting a distinct petname succeeds.
    store
        .set(owner, acc_b, "Bob", [(acc_c, "Charlie")])
        .unwrap();
    assert_eq!(store.get(owner, acc_b), Some("Bob"));

    // Same account can update its own petname via rename.
    store.rename(owner, acc_b, "Robert", []).unwrap();
    assert_eq!(store.get(owner, acc_b), Some("Robert"));

    // Owner listing contains both entries.
    let listed: Vec<(&str, &str)> = store.of_owner(owner).collect();
    assert_eq!(listed.len(), 2);

    // Removing an entry clears it cleanly.
    store.remove(owner, acc_a).unwrap();
    assert_eq!(store.get(owner, acc_a), None);
    assert_eq!(store.of_owner(owner).count(), 1);
}
