//! Property-based tests for `id_store::array_query` snapshot paging, cursor binding, and cancellation.
//!
//! Producer audit batch: 2026-12-25T22:52:04Z (Refs #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::array_address::ArrayAddress;
use id_store::array_query::{
    ArrayQuery, ArraySnapshot, CancelFlag, Cursor, CursorPager, MAX_CURSOR_LEN, QueryError,
    QueryRow, QueryScope, TerminalReason,
};
use proptest::prelude::*;

fn make_addr(parts: &[Vec<u8>]) -> ArrayAddress {
    ArrayAddress::new(parts.iter().map(|p| Some(p.clone())).collect())
}

proptest! {
    #[test]
    fn paging_reconstructs_exact_snapshot_rows_and_rejects_cross_scope_or_tampered_cursors(
        key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        raw_rows in prop::collection::vec(
            (prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=6), 1..=3), prop::collection::vec(any::<u8>(), 0..=16)),
            2..=12
        ),
        max_items in 1usize..=4usize,
    ) {
        prop_assume!(key != other_key);

        // Deduplicate addresses to build a valid ArraySnapshot.
        let mut seen = BTreeSet::new();
        let mut rows = Vec::new();
        for (parts, payload) in raw_rows {
            let addr = make_addr(&parts);
            if seen.insert(addr.encode()) {
                rows.push(QueryRow::new(addr, payload));
            }
        }
        prop_assume!(rows.len() >= 2);

        let snap = ArraySnapshot::new(rows).expect("unique addresses build valid snapshot");
        let pager = CursorPager::new(key);
        let scope = QueryScope::new("tenant-a", "ns-a");
        let query = ArrayQuery::new(ArrayAddress::new(vec![]));

        // Zero max_items is always refused.
        prop_assert_eq!(
            pager.first_page(&scope, &query, &snap, 0, None),
            Err(QueryError::InvalidMaxItems)
        );

        // Walk all pages and verify exact reconstruction.
        let mut collected = Vec::new();
        let mut page = pager.first_page(&scope, &query, &snap, max_items, None).unwrap();
        let mut first_cursor: Option<Cursor> = None;
        loop {
            prop_assert_eq!(page.snapshot(), snap.token());
            collected.extend_from_slice(page.rows());
            match page.next_cursor() {
                Some(cursor) => {
                    prop_assert!(page.truncated());
                    prop_assert!(page.terminal().is_none());
                    prop_assert!(cursor.as_str().len() <= MAX_CURSOR_LEN);
                    if first_cursor.is_none() {
                        first_cursor = Some(cursor.clone());
                    }
                    page = pager.next_page(&scope, &query, &snap, cursor, max_items, None).unwrap();
                }
                None => {
                    prop_assert!(!page.truncated());
                    prop_assert_eq!(page.terminal(), Some(TerminalReason::Completed));
                    break;
                }
            }
        }
        prop_assert_eq!(collected.as_slice(), snap.rows());

        // If a cursor was issued, verify scope isolation and key authentication.
        if let Some(cursor) = first_cursor {
            let other_scope = QueryScope::new("tenant-b", "ns-a");
            prop_assert_eq!(
                pager.next_page(&other_scope, &query, &snap, &cursor, max_items, None),
                Err(QueryError::CursorContextChanged)
            );
            let other_pager = CursorPager::new(other_key);
            prop_assert_eq!(
                other_pager.next_page(&scope, &query, &snap, &cursor, max_items, None),
                Err(QueryError::UnauthenticatedCursor)
            );
        }
    }

    #[test]
    fn oversized_cursor_is_refused_as_malformed_and_cancel_flag_terminates(
        key in any::<[u8; 32]>(),
        extra_len in 1usize..=64usize,
    ) {
        let snap = ArraySnapshot::new(vec![]).unwrap();
        let pager = CursorPager::new(key);
        let scope = QueryScope::new("t", "ns");
        let query = ArrayQuery::new(ArrayAddress::new(vec![]));

        let oversized = Cursor::from_string("0".repeat(MAX_CURSOR_LEN + extra_len));
        prop_assert_eq!(
            pager.next_page(&scope, &query, &snap, &oversized, 1, None),
            Err(QueryError::MalformedCursor)
        );

        let cancel = CancelFlag::new();
        cancel.cancel();
        let page = pager.first_page(&scope, &query, &snap, 1, Some(&cancel)).unwrap();
        prop_assert_eq!(page.terminal(), Some(TerminalReason::Cancelled));
        prop_assert!(page.truncated());
        prop_assert!(page.next_cursor().is_none());
    }
}
