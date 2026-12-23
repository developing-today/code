#![cfg(feature = "world-state")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::Refusal;
use id_core::petname::Petnames;

#[test]
fn set_blocks_other_contact_alleged_names_but_allows_own_alleged_name() {
    let mut store = Petnames::new();
    let alleged = [("acc1", "Alice"), ("acc2", "Bob")];

    // Giving acc2 a petname matching or confusable with acc1's alleged name fails.
    let err = store.set("owner", "acc2", "A1ice", alleged).unwrap_err();
    assert!(matches!(
        err.downcast_ref::<Refusal>(),
        Some(Refusal::Conflict(_))
    ));

    // Giving acc1 its own alleged name succeeds.
    store.set("owner", "acc1", "Alice", alleged).unwrap();
    assert_eq!(store.get("owner", "acc1"), Some("Alice"));
}
