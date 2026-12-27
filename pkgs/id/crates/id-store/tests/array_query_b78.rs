//! Integration contract tests for `id_store::array_query` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::array_address::ArrayAddress;
use id_store::array_query::{
    ArrayQuery, ArraySnapshot, CancelFlag, Cursor, CursorPager, MAX_CURSOR_LEN, QueryError,
    QueryRow, QueryScope, SORT_PROFILE, TerminalReason,
};

fn addr(parts: &[&[u8]]) -> ArrayAddress {
    ArrayAddress::new(parts.iter().map(|p| Some(p.to_vec())).collect())
}

#[test]
fn sort_profile_and_empty_snapshot_contract() {
    assert_eq!(SORT_PROFILE, "address-asc/v1");
    assert_eq!(MAX_CURSOR_LEN, 32_768);

    let snap = ArraySnapshot::new(Vec::new()).unwrap();
    assert!(snap.is_empty());
    assert_eq!(snap.len(), 0);
    assert_eq!(snap.token().to_hex().len(), 64);
    assert_eq!(snap.token().to_string(), snap.token().to_hex());

    let pager = CursorPager::new([7u8; 32]);
    let scope = QueryScope::new("tenant-a", "ns-1");
    assert_eq!(scope.tenant(), "tenant-a");
    assert_eq!(scope.namespace(), "ns-1");

    let query = ArrayQuery::new(addr(&[b"prefix"]));
    let page = pager.first_page(&scope, &query, &snap, 10, None).unwrap();
    assert!(page.rows().is_empty());
    assert!(page.next_cursor().is_none());
    assert!(!page.truncated());
    assert_eq!(page.snapshot(), snap.token());
    assert_eq!(page.terminal(), Some(TerminalReason::Completed));
}

#[test]
fn paging_and_cursor_binding_and_cancellation() {
    let rows = vec![
        QueryRow::new(addr(&[b"k", b"3"]), b"three".to_vec()),
        QueryRow::new(addr(&[b"k", b"1"]), b"one".to_vec()),
        QueryRow::new(addr(&[b"k", b"2"]), b"two".to_vec()),
        QueryRow::new(addr(&[b"other", b"1"]), b"skip".to_vec()),
    ];
    let snap = ArraySnapshot::new(rows).unwrap();
    assert_eq!(snap.len(), 4);

    let pager = CursorPager::new([1u8; 32]);
    let other_pager = CursorPager::new([2u8; 32]);
    let scope = QueryScope::new("t1", "n1");
    let other_scope = QueryScope::new("t2", "n1");
    let query = ArrayQuery::new(addr(&[b"k"]));

    assert_eq!(
        pager
            .first_page(&scope, &query, &snap, 0, None)
            .unwrap_err(),
        QueryError::InvalidMaxItems
    );

    let p1 = pager.first_page(&scope, &query, &snap, 2, None).unwrap();
    assert_eq!(p1.rows().len(), 2);
    assert_eq!(p1.rows()[0].payload(), b"one");
    assert_eq!(p1.rows()[1].payload(), b"two");
    assert!(p1.truncated());
    assert_eq!(p1.terminal(), None);
    let cursor = p1.next_cursor().unwrap().clone();
    assert!(!cursor.as_str().is_empty());

    // Foreign key and changed scope must be rejected.
    assert!(
        other_pager
            .next_page(&scope, &query, &snap, &cursor, 2, None)
            .is_err()
    );
    assert_eq!(
        pager
            .next_page(&other_scope, &query, &snap, &cursor, 2, None)
            .unwrap_err(),
        QueryError::CursorContextChanged
    );

    // Malformed cursor must be rejected.
    let bad = Cursor::from_string(String::from("not-a-valid-cursor"));
    assert!(
        pager
            .next_page(&scope, &query, &snap, &bad, 2, None)
            .is_err()
    );

    // Cancellation produces TerminalReason::Cancelled.
    let cancel = CancelFlag::new();
    assert!(!cancel.is_cancelled());
    cancel.cancel();
    assert!(cancel.is_cancelled());
    let cancelled = pager
        .next_page(&scope, &query, &snap, &cursor, 2, Some(&cancel))
        .unwrap();
    assert_eq!(cancelled.terminal(), Some(TerminalReason::Cancelled));

    // Normal completion delivers the remaining row.
    let p2 = pager
        .next_page(&scope, &query, &snap, &cursor, 2, None)
        .unwrap();
    assert_eq!(p2.rows().len(), 1);
    assert_eq!(p2.rows()[0].payload(), b"three");
    assert!(!p2.truncated());
    assert!(p2.next_cursor().is_none());
    assert_eq!(p2.terminal(), Some(TerminalReason::Completed));
}
