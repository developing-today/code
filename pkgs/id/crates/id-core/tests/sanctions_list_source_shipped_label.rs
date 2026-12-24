#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::sanctions::ListSource;

#[test]
fn list_source_shipped_carries_standing_label_and_round_trips() {
    let shipped = ListSource::shipped();
    assert_eq!(
        shipped,
        ListSource::ShippedStartingPoint {
            label: String::from(ListSource::SHIPPED_LABEL),
        }
    );

    let op = ListSource::OperatorSupplied {
        derivation: String::from("operator export 2026-12-01"),
    };

    for src in [shipped, op] {
        let json = serde_json::to_string(&src).unwrap();
        let back: ListSource = serde_json::from_str(&json).unwrap();
        assert_eq!(back, src);
    }
}
