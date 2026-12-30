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
fn set_refuses_exact_folded_and_confusable_petname_collisions() {
    let mut store = Petnames::new();
    let empty: [(&str, &str); 0] = [];
    store.set("owner", "acc1", "PayPal", empty).unwrap();

    for candidate in ["PayPal", "paypal", "PayPa1", "P\u{0430}yPal"] {
        let err = store.set("owner", "acc2", candidate, empty).unwrap_err();
        assert!(matches!(
            err.downcast_ref::<Refusal>(),
            Some(Refusal::Conflict(_))
        ));
    }
    assert_eq!(store.get("owner", "acc2"), None);
}
