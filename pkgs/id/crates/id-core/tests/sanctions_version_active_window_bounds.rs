#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::boundary::ListVersionRef;
use id_core::sanctions::{ListSource, ListVersion};

#[test]
fn list_version_active_window_is_half_open_and_reference_matches() {
    let mut list = ListVersion {
        id: String::from("op-list"),
        version: 3,
        source: ListSource::shipped(),
        effective_from: 1_000,
        effective_to: None,
        entries: vec![],
        signature: String::new(),
    };

    assert_eq!(
        list.reference(),
        ListVersionRef {
            id: String::from("op-list"),
            version: 3,
        }
    );

    assert!(!list.is_active_at(999));
    assert!(list.is_active_at(1_000));
    assert!(list.is_active_at(5_000));

    list.effective_to = Some(2_000);
    assert!(!list.is_active_at(999));
    assert!(list.is_active_at(1_000));
    assert!(list.is_active_at(1_999));
    assert!(!list.is_active_at(2_000));
    assert!(!list.is_active_at(2_500));
}
