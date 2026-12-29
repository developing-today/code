#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::array_query`
//! (`pkgs/id/crates/id-store/src/array_query.rs`).
//!
//! Run telemetry: model=Gemini (generic runtime), UTC=2026-12-26T11:42:01Z,
//! local=2026-12-26T05:42:01-06:00.

use std::collections::BTreeSet;

use id_core::array_address::ArrayAddress;
use id_core::array_order::cmp_address;
use id_store::array_query::{
    ArrayQuery, ArraySnapshot, CancelFlag, Cursor, CursorPager, MAX_CURSOR_LEN, QueryError,
    QueryRow, QueryScope, TerminalReason,
};
use proptest::prelude::*;

fn addr(parts: &[Vec<u8>]) -> ArrayAddress {
    ArrayAddress::new(parts.iter().map(|p| Some(p.clone())).collect())
}

fn arb_slot() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(b'a'..=b'e', 1..=3)
}

fn arb_rows() -> impl Strategy<Value = Vec<QueryRow>> {
    prop::collection::vec(
        (
            prop::collection::vec(arb_slot(), 1..=3),
            prop::collection::vec(any::<u8>(), 0..=16),
        ),
        0..=18,
    )
    .prop_map(|items| {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for (slots, payload) in items {
            if seen.insert(slots.clone()) {
                out.push(QueryRow::new(addr(&slots), payload));
            }
        }
        out
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_snapshot_token_determinism_hex_format_and_duplicate_rejection(
        rows in arb_rows(),
    ) {
        let snap_fwd = ArraySnapshot::new(rows.clone()).unwrap();
        let mut rev = rows.clone();
        rev.reverse();
        let snap_rev = ArraySnapshot::new(rev).unwrap();

        prop_assert_eq!(snap_fwd.token(), snap_rev.token());
        prop_assert_eq!(snap_fwd.len(), rows.len());
        prop_assert_eq!(snap_fwd.is_empty(), rows.is_empty());

        let hex = snap_fwd.token().to_hex();
        prop_assert_eq!(hex.len(), 64);
        prop_assert_eq!(format!("{}", snap_fwd.token()), hex.clone());
        prop_assert!(hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        // Rows are strictly ascending under cmp_address.
        for pair in snap_fwd.rows().windows(2) {
            prop_assert_eq!(
                cmp_address(pair[0].address().slots(), pair[1].address().slots()),
                std::cmp::Ordering::Less
            );
        }

        if let Some(first) = rows.first() {
            let mut dup = rows.clone();
            dup.push(first.clone());
            prop_assert_eq!(ArraySnapshot::new(dup).unwrap_err(), QueryError::DuplicateAddress);
        }
    }

    #[test]
    fn prop_prefix_paging_matches_oracle_across_page_sizes(
        rows in arb_rows(),
        prefix_slots in prop::collection::vec(arb_slot(), 0..=1),
        max_items in 1usize..=6,
        key in prop::array::uniform32(any::<u8>()),
    ) {
        let snap = ArraySnapshot::new(rows).unwrap();
        let pager = CursorPager::new(key);
        let scope = QueryScope::new("tenant-a", "ns-1");
        let query = ArrayQuery::new(addr(&prefix_slots));

        // Zero max_items is always rejected.
        prop_assert_eq!(
            pager.first_page(&scope, &query, &snap, 0, None),
            Err(QueryError::InvalidMaxItems)
        );

        let expected: Vec<QueryRow> = snap
            .rows()
            .iter()
            .filter(|r| r.address().slots().starts_with(query.prefix().slots()))
            .cloned()
            .collect();

        let mut collected = Vec::new();
        let mut page = pager
            .first_page(&scope, &query, &snap, max_items, None)
            .unwrap();
        loop {
            prop_assert_eq!(page.snapshot(), snap.token());
            prop_assert!(page.rows().len() <= max_items);
            collected.extend_from_slice(page.rows());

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
    fn prop_cursor_rejects_tamper_wrong_key_context_change_expiry_and_oversize(
        rows in arb_rows().prop_filter("need >= 2 rows", |r| r.len() >= 2),
        key_a in prop::array::uniform32(any::<u8>()),
        key_b in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assume!(key_a != key_b);
        let snap = ArraySnapshot::new(rows.clone()).unwrap();
        let pager_a = CursorPager::new(key_a);
        let pager_b = CursorPager::new(key_b);
        let scope = QueryScope::new("t1", "ns1");
        let query = ArrayQuery::new(addr(&[]));

        let page1 = pager_a.first_page(&scope, &query, &snap, 1, None).unwrap();
        let cursor = page1.next_cursor().unwrap().clone();

        // Wrong key -> UnauthenticatedCursor
        prop_assert_eq!(
            pager_b.next_page(&scope, &query, &snap, &cursor, 1, None),
            Err(QueryError::UnauthenticatedCursor)
        );

        // Single hex char flip -> UnauthenticatedCursor
        let mut tampered = cursor.as_str().to_owned();
        let last = tampered.pop().unwrap();
        tampered.push(if last == '0' { '1' } else { '0' });
        prop_assert_eq!(
            pager_a.next_page(&scope, &query, &snap, &Cursor::from_string(tampered), 1, None),
            Err(QueryError::UnauthenticatedCursor)
        );

        // Oversized cursor -> MalformedCursor
        let oversized = Cursor::from_string("0".repeat(MAX_CURSOR_LEN + 2));
        prop_assert_eq!(
            pager_a.next_page(&scope, &query, &snap, &oversized, 1, None),
            Err(QueryError::MalformedCursor)
        );

        // Different scope -> CursorContextChanged
        let other_scope = QueryScope::new("t2", "ns1");
        prop_assert_eq!(
            pager_a.next_page(&other_scope, &query, &snap, &cursor, 1, None),
            Err(QueryError::CursorContextChanged)
        );

        // Different snapshot -> CursorExpired
        let mut altered = rows;
        altered.pop();
        let snap2 = ArraySnapshot::new(altered).unwrap();
        prop_assert_eq!(
            pager_a.next_page(&scope, &query, &snap2, &cursor, 1, None),
            Err(QueryError::CursorExpired)
        );
    }

    #[test]
    fn prop_cancelled_flag_always_produces_cancelled_terminal_page(
        rows in arb_rows(),
        max_items in 1usize..=8,
    ) {
        let snap = ArraySnapshot::new(rows).unwrap();
        let pager = CursorPager::new([0x42u8; 32]);
        let scope = QueryScope::new("t", "ns");
        let query = ArrayQuery::new(addr(&[]));
        let flag = CancelFlag::new();
        flag.cancel();

        let page = pager
            .first_page(&scope, &query, &snap, max_items, Some(&flag))
            .unwrap();
        prop_assert!(page.rows().is_empty());
        prop_assert!(page.truncated());
        prop_assert_eq!(page.next_cursor(), None);
        prop_assert_eq!(page.terminal(), Some(TerminalReason::Cancelled));
    }
}
