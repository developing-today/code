//! Property-based audit suite for `id_store::array_query` (Pass 4, run 115459).
//!
//! Audited module: `pkgs/id/crates/id-store/src/array_query.rs`
//! Refs #10202, Refs #10274, Refs #9119

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::array_address::ArrayAddress;
use id_core::array_order::cmp_address;
use id_store::array_query::{
    ArrayQuery, ArraySnapshot, CancelFlag, Cursor, CursorPager, MAX_CURSOR_LEN, QueryError,
    QueryRow, QueryScope, SORT_PROFILE, TerminalReason,
};
use proptest::prelude::*;

fn make_addr(parts: &[Vec<u8>]) -> ArrayAddress {
    ArrayAddress::new(parts.iter().map(|p| Some(p.clone())).collect())
}

fn arb_unique_rows() -> impl Strategy<Value = Vec<QueryRow>> {
    prop::collection::vec(
        (
            prop::collection::vec(prop::collection::vec(b'a'..=b'f', 1..=3), 1..=3),
            prop::collection::vec(any::<u8>(), 0..=12),
        ),
        1..=16,
    )
    .prop_map(|items| {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for (slots, payload) in items {
            if seen.insert(slots.clone()) {
                out.push(QueryRow::new(make_addr(&slots), payload));
            }
        }
        out
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn snapshot_orders_canonically_is_permutation_invariant_and_rejects_duplicates(
        rows in arb_unique_rows(),
    ) {
        prop_assert_eq!(SORT_PROFILE, "address-asc/v1");
        let snap_fwd = ArraySnapshot::new(rows.clone()).unwrap();
        let mut rev = rows.clone();
        rev.reverse();
        let snap_rev = ArraySnapshot::new(rev).unwrap();

        prop_assert_eq!(snap_fwd.token(), snap_rev.token());
        prop_assert_eq!(snap_fwd.token().to_hex().len(), 64);
        prop_assert_eq!(snap_fwd.len(), rows.len());
        prop_assert!(!snap_fwd.is_empty());

        for pair in snap_fwd.rows().windows(2) {
            prop_assert!(cmp_address(pair[0].address().slots(), pair[1].address().slots()).is_lt());
        }

        // Adding a duplicate address fails closed with DuplicateAddress.
        let mut dup_rows = rows.clone();
        dup_rows.push(rows[0].clone());
        prop_assert_eq!(
            ArraySnapshot::new(dup_rows).unwrap_err(),
            QueryError::DuplicateAddress
        );
    }

    #[test]
    fn cursor_paging_reconstructs_exact_ordered_slice_across_page_sizes(
        key in any::<[u8; 32]>(),
        rows in arb_unique_rows(),
        page_size in 1usize..=5,
    ) {
        let snap = ArraySnapshot::new(rows).unwrap();
        let pager = CursorPager::new(key);
        let scope = QueryScope::new("tenant-alpha", "ns-main");
        let query = ArrayQuery::new(ArrayAddress::new(Vec::new()));

        // Zero max_items always fails closed.
        prop_assert_eq!(
            pager.first_page(&scope, &query, &snap, 0, None).unwrap_err(),
            QueryError::InvalidMaxItems
        );

        let mut collected = Vec::new();
        let mut page = pager.first_page(&scope, &query, &snap, page_size, None).unwrap();
        loop {
            prop_assert_eq!(page.snapshot(), snap.token());
            prop_assert!(page.rows().len() <= page_size);
            collected.extend_from_slice(page.rows());
            match page.next_cursor() {
                Some(cursor) => {
                    prop_assert!(page.truncated());
                    prop_assert!(page.terminal().is_none());
                    prop_assert!(cursor.as_str().len() <= MAX_CURSOR_LEN);
                    page = pager
                        .next_page(&scope, &query, &snap, cursor, page_size, None)
                        .unwrap();
                }
                None => {
                    prop_assert!(!page.truncated());
                    prop_assert_eq!(page.terminal(), Some(TerminalReason::Completed));
                    break;
                }
            }
        }

        prop_assert_eq!(collected.as_slice(), snap.rows());
    }

    #[test]
    fn cursor_rejects_foreign_key_scope_change_expiry_and_malformed_inputs(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        rows in arb_unique_rows(),
        bad_cursor in "[^0-9a-fA-F]{1,24}",
    ) {
        prop_assume!(key_a != key_b);
        prop_assume!(rows.len() >= 2);

        let snap = ArraySnapshot::new(rows.clone()).unwrap();
        let pager_a = CursorPager::new(key_a);
        let pager_b = CursorPager::new(key_b);
        let scope_a = QueryScope::new("tenant-a", "ns-1");
        let scope_b = QueryScope::new("tenant-b", "ns-1");
        let query = ArrayQuery::new(ArrayAddress::new(Vec::new()));

        let first = pager_a.first_page(&scope_a, &query, &snap, 1, None).unwrap();
        let cursor = first.next_cursor().unwrap();

        // Wrong signing key -> UnauthenticatedCursor.
        prop_assert_eq!(
            pager_b.next_page(&scope_a, &query, &snap, cursor, 1, None).unwrap_err(),
            QueryError::UnauthenticatedCursor
        );
        // Changed scope -> CursorContextChanged.
        prop_assert_eq!(
            pager_a.next_page(&scope_b, &query, &snap, cursor, 1, None).unwrap_err(),
            QueryError::CursorContextChanged
        );
        // Different snapshot -> CursorExpired.
        let other_snap = ArraySnapshot::new(vec![rows[0].clone()]).unwrap();
        prop_assert_eq!(
            pager_a
                .next_page(&scope_a, &query, &other_snap, cursor, 1, None)
                .unwrap_err(),
            QueryError::CursorExpired
        );
        // Malformed / non-hex cursor -> MalformedCursor.
        prop_assert_eq!(
            pager_a
                .next_page(&scope_a, &query, &snap, &Cursor::from_string(bad_cursor), 1, None)
                .unwrap_err(),
            QueryError::MalformedCursor
        );
    }

    #[test]
    fn cancelled_flag_terminates_page_observably(
        key in any::<[u8; 32]>(),
        rows in arb_unique_rows(),
    ) {
        let snap = ArraySnapshot::new(rows).unwrap();
        let pager = CursorPager::new(key);
        let scope = QueryScope::new("tenant-c", "ns-c");
        let query = ArrayQuery::new(ArrayAddress::new(Vec::new()));

        let cancel = CancelFlag::new();
        prop_assert!(!cancel.is_cancelled());
        cancel.cancel();
        prop_assert!(cancel.is_cancelled());

        let page = pager
            .first_page(&scope, &query, &snap, 10, Some(&cancel))
            .unwrap();
        prop_assert_eq!(page.terminal(), Some(TerminalReason::Cancelled));
        prop_assert!(page.next_cursor().is_none());
    }
}
