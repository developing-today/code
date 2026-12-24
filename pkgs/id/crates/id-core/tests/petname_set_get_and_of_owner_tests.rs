#![cfg(feature = "world-state")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::petname::Petnames;

#[test]
fn set_get_replace_and_owner_isolation() {
    let mut store = Petnames::new();
    let empty: [(&str, &str); 0] = [];

    store.set("owner1", "acc-b", "  Bravo ", empty).unwrap();
    store.set("owner1", "acc-a", "Alpha", empty).unwrap();
    // Different owner may reuse the same petname freely.
    store.set("owner2", "acc-z", "Alpha", empty).unwrap();

    assert_eq!(store.get("owner1", "acc-b"), Some("Bravo"));
    assert_eq!(store.get("owner1", "acc-z"), None);
    assert_eq!(store.get("owner2", "acc-z"), Some("Alpha"));

    // Replacing own petname succeeds.
    store.set("owner1", "acc-b", "Beta", empty).unwrap();
    assert_eq!(store.get("owner1", "acc-b"), Some("Beta"));

    let entries: Vec<(&str, &str)> = store.of_owner("owner1").collect();
    assert_eq!(entries, vec![("acc-a", "Alpha"), ("acc-b", "Beta")]);
}
