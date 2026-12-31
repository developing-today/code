//! Pass-5 property-based audit tests for `id_store::array_query`
//! (Refs #10202, Refs #10274, Refs #9119).
//!
//! Covers:
//! - Empty snapshot immediate completion and prefix-scoped `ArrayQuery`
//!   filtering in canonical `cmp_address` order across arbitrary page sizes.
//! - Cursor security & binding guards: wrong HMAC key
//!   (`UnauthenticatedCursor`), changed tenant/namespace/prefix
//!   (`CursorContextChanged`), changed snapshot (`CursorExpired`), and
//!   malformed cursor strings (`MalformedCursor`).
//! - Observable cancellation via `CancelFlag` returning
//!   `TerminalReason::Cancelled` on both `first_page` and `next_page`.

use std::collections::BTreeSet;

use id_core::array_address::ArrayAddress;
use id_core::array_order::cmp_address;
use id_store::array_query::{
    ArrayQuery, ArraySnapshot, CancelFlag, Cursor, CursorPager, QueryError, QueryRow, QueryScope,
    TerminalReason,
};
use proptest::prelude::*;

fn make_addr(parts: &[Vec<u8>]) -> ArrayAddress {
    ArrayAddress::new(parts.iter().map(|p| Some(p.clone())).collect())
}

fn arb_prefixed_rows() -> impl Strategy<Value = Vec<QueryRow>> {
    prop::collection::vec(
        (
            prop_oneof![Just(b"alpha".to_vec()), Just(b"beta".to_vec())],
            prop::collection::vec(b'a'..=b'h', 1..=4),
            prop::collection::vec(any::<u8>(), 0..=16),
        ),
        2..=14,
    )
    .prop_map(|items| {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for (prefix, suffix, payload) in items {
            let slots = vec![prefix, suffix];
            if seen.insert(slots.clone()) {
                out.push(QueryRow::new(make_addr(&slots), payload));
            }
        }
        out
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Empty snapshots complete immediately; prefix-scoped `ArrayQuery`
    /// returns strictly matching rows in canonical `cmp_address` order across
    /// arbitrary page sizes.
    #[test]
    fn prop_prefix_filtering_and_empty_snapshot_completion(
        key in any::<[u8; 32]>(),
        rows in arb_prefixed_rows(),
        page_size in 1usize..=4usize,
    ) {
        let pager = CursorPager::new(key);
        let scope = QueryScope::new("tenant-p5", "ns-p5");

        let empty_snap = ArraySnapshot::new(Vec::new())
            .map_err(|err| TestCaseError::fail(format!("empty snapshot failed: {err}")))?;
        prop_assert!(empty_snap.is_empty());
        prop_assert_eq!(empty_snap.len(), 0);
        let empty_query = ArrayQuery::new(ArrayAddress::new(Vec::new()));
        let empty_page = pager
            .first_page(&scope, &empty_query, &empty_snap, page_size, None)
            .map_err(|err| TestCaseError::fail(format!("empty first_page failed: {err}")))?;
        prop_assert!(empty_page.rows().is_empty());
        prop_assert!(!empty_page.truncated());
        prop_assert!(empty_page.next_cursor().is_none());
        prop_assert_eq!(empty_page.terminal(), Some(TerminalReason::Completed));

        let snap = ArraySnapshot::new(rows.clone())
            .map_err(|err| TestCaseError::fail(format!("snapshot failed: {err}")))?;
        let alpha_prefix = make_addr(&[b"alpha".to_vec()]);
        let query = ArrayQuery::new(alpha_prefix);

        let mut collected = Vec::new();
        let mut page = pager
            .first_page(&scope, &query, &snap, page_size, None)
            .map_err(|err| TestCaseError::fail(format!("alpha first_page failed: {err}")))?;
        loop {
            prop_assert!(page.rows().len() <= page_size);
            collected.extend_from_slice(page.rows());
            match page.next_cursor() {
                Some(cursor) => {
                    prop_assert!(page.truncated());
                    page = pager
                        .next_page(&scope, &query, &snap, cursor, page_size, None)
                        .map_err(|err| TestCaseError::fail(format!("alpha next_page failed: {err}")))?;
                }
                None => {
                    prop_assert!(!page.truncated());
                    prop_assert_eq!(page.terminal(), Some(TerminalReason::Completed));
                    break;
                }
            }
        }

        let expected_count = rows
            .iter()
            .filter(|r| r.address().slots().first() == Some(&Some(b"alpha".to_vec())))
            .count();
        prop_assert_eq!(collected.len(), expected_count);
        for row in &collected {
            prop_assert_eq!(row.address().slots().first(), Some(&Some(b"alpha".to_vec())));
        }
        for pair in collected.windows(2) {
            prop_assert!(cmp_address(pair[0].address().slots(), pair[1].address().slots()).is_lt());
        }
    }

    /// Cursors reject wrong pager keys (`UnauthenticatedCursor`), mismatched
    /// tenant/namespace/query (`CursorContextChanged`), mutated snapshots
    /// (`CursorExpired`), and malformed strings (`MalformedCursor`).
    #[test]
    fn prop_cursor_authentication_scope_snapshot_and_malformed_guards(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        rows in arb_prefixed_rows(),
        bad_str in "[!@#]{1,12}",
    ) {
        prop_assume!(key_a != key_b);
        prop_assume!(rows.len() >= 2);

        let snap = ArraySnapshot::new(rows.clone())
            .map_err(|err| TestCaseError::fail(format!("snapshot failed: {err}")))?;
        let pager_a = CursorPager::new(key_a);
        let pager_b = CursorPager::new(key_b);
        let scope = QueryScope::new("tenant-a", "ns-1");
        let query = ArrayQuery::new(ArrayAddress::new(Vec::new()));

        let page1 = pager_a
            .first_page(&scope, &query, &snap, 1, None)
            .map_err(|err| TestCaseError::fail(format!("first_page failed: {err}")))?;
        let cursor = page1
            .next_cursor()
            .ok_or_else(|| TestCaseError::fail("expected next_cursor for >=2 rows with page_size=1"))?;

        // Wrong HMAC key -> UnauthenticatedCursor.
        prop_assert_eq!(
            pager_b.next_page(&scope, &query, &snap, cursor, 1, None),
            Err(QueryError::UnauthenticatedCursor)
        );

        // Changed tenant -> CursorContextChanged.
        let other_tenant = QueryScope::new("tenant-b", "ns-1");
        prop_assert_eq!(
            pager_a.next_page(&other_tenant, &query, &snap, cursor, 1, None),
            Err(QueryError::CursorContextChanged)
        );

        // Changed namespace -> CursorContextChanged.
        let other_ns = QueryScope::new("tenant-a", "ns-2");
        prop_assert_eq!(
            pager_a.next_page(&other_ns, &query, &snap, cursor, 1, None),
            Err(QueryError::CursorContextChanged)
        );

        // Changed query prefix -> CursorContextChanged.
        let other_query = ArrayQuery::new(make_addr(&[b"alpha".to_vec()]));
        prop_assert_eq!(
            pager_a.next_page(&scope, &other_query, &snap, cursor, 1, None),
            Err(QueryError::CursorContextChanged)
        );

        // Different snapshot (extra row) -> CursorExpired.
        let mut extra_rows = rows;
        extra_rows.push(QueryRow::new(
            make_addr(&[b"zzz".to_vec(), b"extra".to_vec()]),
            vec![9],
        ));
        let snap2 = ArraySnapshot::new(extra_rows)
            .map_err(|err| TestCaseError::fail(format!("snap2 failed: {err}")))?;
        prop_assert_eq!(
            pager_a.next_page(&scope, &query, &snap2, cursor, 1, None),
            Err(QueryError::CursorExpired)
        );

        // Malformed cursor string -> MalformedCursor.
        let malformed = Cursor::from_string(bad_str);
        prop_assert_eq!(
            pager_a.next_page(&scope, &query, &snap, &malformed, 1, None),
            Err(QueryError::MalformedCursor)
        );
    }

    /// Triggering `CancelFlag::cancel` yields `TerminalReason::Cancelled` on
    /// both `first_page` and `next_page` rather than silently completing.
    #[test]
    fn prop_cancel_flag_terminates_paging_observably(
        key in any::<[u8; 32]>(),
        rows in arb_prefixed_rows(),
    ) {
        prop_assume!(rows.len() >= 2);
        let snap = ArraySnapshot::new(rows)
            .map_err(|err| TestCaseError::fail(format!("snapshot failed: {err}")))?;
        let pager = CursorPager::new(key);
        let scope = QueryScope::new("tenant-c", "ns-c");
        let query = ArrayQuery::new(ArrayAddress::new(Vec::new()));

        let flag = CancelFlag::new();
        prop_assert!(!flag.is_cancelled());

        let page1 = pager
            .first_page(&scope, &query, &snap, 1, Some(&flag))
            .map_err(|err| TestCaseError::fail(format!("first_page failed: {err}")))?;
        let cursor = page1
            .next_cursor()
            .ok_or_else(|| TestCaseError::fail("expected cursor on page1"))?;

        flag.cancel();
        prop_assert!(flag.is_cancelled());

        let cancelled_first = pager
            .first_page(&scope, &query, &snap, 1, Some(&flag))
            .map_err(|err| TestCaseError::fail(format!("cancelled first_page failed: {err}")))?;
        prop_assert_eq!(cancelled_first.terminal(), Some(TerminalReason::Cancelled));
        prop_assert!(cancelled_first.next_cursor().is_none());

        let cancelled_next = pager
            .next_page(&scope, &query, &snap, cursor, 1, Some(&flag))
            .map_err(|err| TestCaseError::fail(format!("cancelled next_page failed: {err}")))?;
        prop_assert_eq!(cancelled_next.terminal(), Some(TerminalReason::Cancelled));
        prop_assert!(cancelled_next.next_cursor().is_none());
    }
}
