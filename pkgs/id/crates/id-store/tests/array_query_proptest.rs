//! Property-based tests for `id_store::array_query`.
//!
//! Validates snapshot permutation-invariant token determinism, duplicate
//! address rejection, full pagination completeness across arbitrary page sizes,
//! authenticated cursor tamper/oversize/context/expiry fail-closed handling,
//! and observable cancellation semantics.
//!
//! Refs #10274, #10202, #9119, #9083, #9114, #4405, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_core::array_address::ArrayAddress;
use id_core::array_order::cmp_address;
use id_store::array_query::{
    ArrayQuery, ArraySnapshot, CancelFlag, Cursor, CursorPager, MAX_CURSOR_LEN, QueryError,
    QueryRow, QueryScope, TerminalReason,
};
use proptest::prelude::*;

fn make_addr(parts: &[Vec<u8>]) -> ArrayAddress {
    ArrayAddress::new(parts.iter().map(|p| Some(p.clone())).collect())
}

fn arb_slot() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(b'a'..=b'f', 1..=4)
}

fn arb_unique_rows() -> impl Strategy<Value = Vec<QueryRow>> {
    prop::collection::vec(
        (
            prop::collection::vec(arb_slot(), 1..=3),
            prop::collection::vec(any::<u8>(), 0..=16),
        ),
        0..=20,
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
    #[test]
    fn snapshot_token_is_permutation_invariant_and_rejects_duplicates(
        rows in arb_unique_rows(),
    ) {
        let snap1 = ArraySnapshot::new(rows.clone()).unwrap();
        let mut rev = rows.clone();
        rev.reverse();
        let snap2 = ArraySnapshot::new(rev).unwrap();

        prop_assert_eq!(snap1.token(), snap2.token());
        prop_assert_eq!(snap1.len(), rows.len());
        prop_assert_eq!(snap1.is_empty(), rows.is_empty());

        if let Some(first) = rows.first().cloned() {
            let mut with_dup = rows;
            with_dup.push(first);
            prop_assert_eq!(ArraySnapshot::new(with_dup).unwrap_err(), QueryError::DuplicateAddress);
        }
    }

    #[test]
    fn pagination_collects_exact_matching_subset_in_address_order(
        rows in arb_unique_rows(),
        prefix_slots in prop::collection::vec(arb_slot(), 0..=2),
        max_items in 1usize..=5usize,
        key in prop::array::uniform32(any::<u8>()),
    ) {
        let snap = ArraySnapshot::new(rows.clone()).unwrap();
        let pager = CursorPager::new(key);
        let scope = QueryScope::new("tenant-prop", "ns-prop");
        let prefix = make_addr(&prefix_slots);
        let query = ArrayQuery::new(prefix.clone());

        // max_items == 0 must always fail with InvalidMaxItems.
        prop_assert_eq!(
            pager.first_page(&scope, &query, &snap, 0, None).unwrap_err(),
            QueryError::InvalidMaxItems
        );

        // Compute expected matching rows sorted by cmp_address.
        let mut expected: Vec<QueryRow> = rows
            .into_iter()
            .filter(|r| r.address().slots().starts_with(prefix.slots()))
            .collect();
        expected.sort_by(|a, b| cmp_address(a.address().slots(), b.address().slots()));

        // Walk all pages.
        let mut collected = Vec::new();
        let mut page = pager.first_page(&scope, &query, &snap, max_items, None).unwrap();
        loop {
            prop_assert_eq!(page.snapshot(), snap.token());
            prop_assert!(page.rows().len() <= max_items);
            collected.extend(page.rows().iter().cloned());
            match page.next_cursor() {
                Some(cursor) => {
                    prop_assert!(page.truncated());
                    prop_assert_eq!(page.terminal(), None);
                    prop_assert!(cursor.as_str().len() <= MAX_CURSOR_LEN);
                    page = pager
                        .next_page(&scope, &query, &snap, cursor, max_items, None)
                        .unwrap();
                }
                None => {
                    prop_assert!(!page.truncated());
                    prop_assert_eq!(page.terminal(), Some(TerminalReason::Completed));
                    break;
                }
            }
        }

        prop_assert_eq!(collected, expected);
    }

    #[test]
    fn cursor_security_boundaries_fail_closed(
        key1 in prop::array::uniform32(any::<u8>()),
        flip_pos in 0usize..64usize,
        extra_len in 1usize..=64usize,
    ) {
        // Ensure a distinct second key.
        let mut key2 = key1;
        key2[0] ^= 0xFF;

        let rows = vec![
            QueryRow::new(make_addr(&[b"a".to_vec(), b"1".to_vec()]), b"v1".to_vec()),
            QueryRow::new(make_addr(&[b"a".to_vec(), b"2".to_vec()]), b"v2".to_vec()),
            QueryRow::new(make_addr(&[b"a".to_vec(), b"3".to_vec()]), b"v3".to_vec()),
        ];
        let snap = ArraySnapshot::new(rows.clone()).unwrap();
        let mut rows2 = rows;
        rows2.push(QueryRow::new(
            make_addr(&[b"a".to_vec(), b"4".to_vec()]),
            b"v4".to_vec(),
        ));
        let snap2 = ArraySnapshot::new(rows2).unwrap();

        let pager1 = CursorPager::new(key1);
        let pager2 = CursorPager::new(key2);
        let scope1 = QueryScope::new("t1", "n1");
        let scope2 = QueryScope::new("t2", "n1");
        let query1 = ArrayQuery::new(make_addr(&[b"a".to_vec()]));
        let query2 = ArrayQuery::new(make_addr(&[b"b".to_vec()]));

        let p1 = pager1.first_page(&scope1, &query1, &snap, 1, None).unwrap();
        let cursor = p1.next_cursor().unwrap().clone();

        // Wrong key -> UnauthenticatedCursor.
        prop_assert_eq!(
            pager2.next_page(&scope1, &query1, &snap, &cursor, 1, None).unwrap_err(),
            QueryError::UnauthenticatedCursor
        );

        // Tampered hex nibble -> UnauthenticatedCursor.
        let mut chars: Vec<char> = cursor.as_str().chars().collect();
        let idx = flip_pos % chars.len();
        chars[idx] = if chars[idx] == '0' { '1' } else { '0' };
        let tampered = Cursor::from_string(chars.into_iter().collect());
        prop_assert_eq!(
            pager1.next_page(&scope1, &query1, &snap, &tampered, 1, None).unwrap_err(),
            QueryError::UnauthenticatedCursor
        );

        // Oversized cursor -> MalformedCursor.
        let oversized = Cursor::from_string("a".repeat(MAX_CURSOR_LEN + extra_len));
        prop_assert_eq!(
            pager1.next_page(&scope1, &query1, &snap, &oversized, 1, None).unwrap_err(),
            QueryError::MalformedCursor
        );

        // Changed scope or changed query -> CursorContextChanged.
        prop_assert_eq!(
            pager1.next_page(&scope2, &query1, &snap, &cursor, 1, None).unwrap_err(),
            QueryError::CursorContextChanged
        );
        prop_assert_eq!(
            pager1.next_page(&scope1, &query2, &snap, &cursor, 1, None).unwrap_err(),
            QueryError::CursorContextChanged
        );

        // Different snapshot -> CursorExpired.
        prop_assert_eq!(
            pager1.next_page(&scope1, &query1, &snap2, &cursor, 1, None).unwrap_err(),
            QueryError::CursorExpired
        );

        // Cancelled stream produces observable TerminalReason::Cancelled.
        let cancel = CancelFlag::new();
        cancel.cancel();
        let cancelled = pager1
            .next_page(&scope1, &query1, &snap, &cursor, 1, Some(&cancel))
            .unwrap();
        prop_assert_eq!(cancelled.terminal(), Some(TerminalReason::Cancelled));
        prop_assert!(cancelled.next_cursor().is_none());
    }
}
