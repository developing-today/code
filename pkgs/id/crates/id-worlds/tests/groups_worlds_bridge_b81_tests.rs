#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_worlds::groups::worlds::{Isolation, Markers, Worlds};

#[test]
fn isolation_as_str_and_empty_worlds_fold() {
    assert_eq!(Isolation::Isolated.as_str(), "isolated");
    assert_eq!(Isolation::Unisolated.as_str(), "unisolated");
    assert_eq!(Isolation::default(), Isolation::Isolated);

    let empty = Worlds::empty();
    assert!(empty.projection("w1").is_none());
    assert_eq!(empty.markers("w1").isolation, Isolation::Isolated);
    assert!(!empty.markers("w1").cross_write);

    let mut markers = BTreeMap::new();
    markers.insert(
        "w1".to_owned(),
        Markers {
            isolation: Isolation::Unisolated,
            cross_write: true,
        },
    );
    let folded = Worlds::fold(&BTreeMap::new(), markers).unwrap();
    assert_eq!(folded.markers("w1").isolation, Isolation::Unisolated);
    assert!(folded.markers("w1").cross_write);
}
