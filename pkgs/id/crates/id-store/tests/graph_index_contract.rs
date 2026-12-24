#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::graph_index::{
    Continuation, INDEX_SCHEMA, Order, ROW_CEILING, ScanCost, ScanPage,
};

#[test]
fn graph_index_orders_continuation_and_scan_page() {
    assert!(INDEX_SCHEMA >= 1);
    assert!(ROW_CEILING >= 100);
    assert_eq!(Order::ALL.len(), 3);
    assert_eq!(Order::Spo.name(), "spo");
    assert_eq!(Order::Pos.name(), "pos");
    assert_eq!(Order::Osp.name(), "osp");

    let cont = Continuation::from_bytes(vec![1, 2, 3, 4]);
    assert_eq!(cont.as_bytes(), &[1, 2, 3, 4]);

    let done_page = ScanPage {
        order: Order::Spo,
        rows: Vec::new(),
        next: None,
        cost: ScanCost {
            scanned_rows: 0,
            scanned_bytes: 0,
        },
    };
    assert!(done_page.complete());

    let partial_page = ScanPage {
        order: Order::Spo,
        rows: Vec::new(),
        next: Some(cont),
        cost: ScanCost {
            scanned_rows: 10,
            scanned_bytes: 512,
        },
    };
    assert!(!partial_page.complete());
}
