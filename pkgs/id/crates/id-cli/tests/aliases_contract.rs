//! ABI.md drift audit (Run 268, 2027-01-02T09:16:09Z, base ab5c01c2a75b):
//! Pure Rust host-side integration test for `id_cli::aliases` (`ALIAS_NAME`, `Named`,
//! `Object`, `Shown`, `aliases_of`, `rows`). Verified zero FFI exports or Roc platform
//! ABI symbols and zero code-vs-spec drift (Refs #20792, Refs #20785).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_cli::aliases::{ALIAS_NAME, Named, Object, Shown, aliases_of, rows};
use p2panda_core::Hash;

#[test]
fn aliases_rows_respect_pet_name_and_primary_precedence() {
    assert_eq!(ALIAS_NAME, "alias");

    let s1 = Hash::digest(b"subject-one");
    let s2 = Hash::digest(b"subject-two");
    let s3 = Hash::digest(b"subject-three");

    let named = vec![
        Named {
            subject: s1,
            name: "One".to_owned(),
        },
        Named {
            subject: s2,
            name: "Two".to_owned(),
        },
        Named {
            subject: s3,
            name: "Three".to_owned(),
        },
    ];

    let mut primaries = BTreeMap::new();
    primaries.insert(Object::Group(s1), "primary-one".to_owned());
    primaries.insert(Object::Group(s2), "primary-two".to_owned());

    let mut pets = BTreeMap::new();
    pets.insert(s1, "my-pet-one".to_owned());

    assert!(aliases_of(&[], &s1).is_empty());

    let out = rows(&named, &[], &primaries, &pets);
    assert_eq!(out.len(), 3);
    assert_eq!(out[0].shown, Shown::PetName("my-pet-one".to_owned()));
    assert_eq!(out[1].shown, Shown::Primary("primary-two".to_owned()));
    assert_eq!(out[2].shown, Shown::Unnamed);
    assert_ne!(out[0].prefix, out[1].prefix);
}
