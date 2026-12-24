#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::sanctions::{ListSource, ListVersion, SanctionsEntry};

#[test]
fn sanctions_entry_keys_names_and_version_lookup() {
    let country = SanctionsEntry::Country {
        code: String::from("ZZ"),
    };
    let entity = SanctionsEntry::Entity {
        native_id: String::from("ENT-42"),
        names: BTreeSet::from([String::from("Acme Shipping")]),
    };
    let person = SanctionsEntry::Person {
        native_id: String::from("PER-99"),
        names: BTreeSet::from([String::from("Alex Example")]),
        date_of_birth: Some(String::from("1980-01-01")),
    };

    assert_eq!(country.key(), "ZZ");
    assert!(country.names().is_none());
    assert_eq!(entity.key(), "ENT-42");
    assert_eq!(entity.names().unwrap().len(), 1);
    assert_eq!(person.key(), "PER-99");
    assert!(person.names().unwrap().contains("Alex Example"));

    let list = ListVersion {
        id: String::from("test-list"),
        version: 1,
        source: ListSource::shipped(),
        effective_from: 100,
        effective_to: None,
        entries: vec![country.clone(), entity.clone(), person.clone()],
        signature: String::new(),
    };

    assert_eq!(list.entry("ZZ"), Some(&country));
    assert_eq!(list.entry("ENT-42"), Some(&entity));
    assert_eq!(list.entry("PER-99"), Some(&person));
    assert_eq!(list.entry("MISSING"), None);
}
