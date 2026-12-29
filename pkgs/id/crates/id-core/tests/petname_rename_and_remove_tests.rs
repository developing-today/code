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
fn rename_and_remove_enforce_existence_and_release_names() {
    let mut store = Petnames::new();
    let empty: [(&str, &str); 0] = [];

    let err_ren = store.rename("owner", "acc1", "New", empty).unwrap_err();
    assert!(matches!(
        err_ren.downcast_ref::<Refusal>(),
        Some(Refusal::NotFound(_))
    ));
    let err_rem = store.remove("owner", "acc1").unwrap_err();
    assert!(matches!(
        err_rem.downcast_ref::<Refusal>(),
        Some(Refusal::NotFound(_))
    ));

    store.set("owner", "acc1", "First", empty).unwrap();
    store.rename("owner", "acc1", "Second", empty).unwrap();
    assert_eq!(store.get("owner", "acc1"), Some("Second"));

    store.remove("owner", "acc1").unwrap();
    assert_eq!(store.get("owner", "acc1"), None);

    // Freed name can now be assigned to another contact.
    store.set("owner", "acc2", "Second", empty).unwrap();
    assert_eq!(store.get("owner", "acc2"), Some("Second"));
}
