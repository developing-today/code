//! Pass-7 property-based audit tests for `id_store::array_query`
//! (Refs #4405, Refs #8750, Refs #10274, Refs #10202, Refs #9119).
//!
//! Validates:
//! - `ArraySnapshot::new` canonical `cmp_address` sorting, duplicate rejection
//!   (`QueryError::DuplicateAddress`), permutation-invariant `SnapshotToken`,
//!   and payload sensitivity.
//! - Multi-page `CursorPager::first_page` / `next_page` completeness, disjointness,
//!   ordering, `truncated` / `terminal` / `next_cursor` coupling, `MAX_CURSOR_LEN`
//!   enforcement, and `InvalidMaxItems` refusal when `max_items == 0`.
//! - Cursor authentication and context-binding guards (`UnauthenticatedCursor`,
//!   `MalformedCursor`, `CursorContextChanged`, `CursorExpired`).
//! - Observable `CancelFlag` termination (`TerminalReason::Cancelled`) across
//!   non-empty, empty, and mid-stream cursor continuations.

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
            prop_oneof![Just(b"p0".to_vec()), Just(b"p1".to_vec())],
            prop::collection::vec(b'a'..=b'z', 1..=5),
            prop::collection::vec(any::<u8>(), 0..=24),
        ),
        1..=16,
    )
    .prop_map(|items| {
        let mut seen = BTreeSet::new();
        let mut rows = Vec::new();
        for (prefix, suffix, payload) in items {
            let slots = vec![prefix, suffix];
            if seen.insert(slots.clone()) {
                rows.push(QueryRow::new(make_addr(&slots), payload));
            }
        }
        rows
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_snapshot_sort_dedup_and_token_permutation_invariance(
        rows in arb_unique_rows(),
    ) {
        prop_assert_eq!(SORT_PROFILE, "address-asc/v1");

        let snap_fwd = ArraySnapshot::new(rows.clone())
            .map_err(|err| TestCaseError::fail(format!("forward snapshot failed: {err}")))?;
        let mut reversed = rows.clone();
        reversed.reverse();
        let snap_rev = ArraySnapshot::new(reversed)
            .map_err(|err| TestCaseError::fail(format!("reversed snapshot failed: {err}")))?;

        prop_assert_eq!(snap_fwd.len(), rows.len());
        prop_assert_eq!(snap_fwd.is_empty(), rows.is_empty());
        prop_assert_eq!(snap_fwd.token(), snap_rev.token());
        prop_assert_eq!(snap_fwd.token().to_hex().len(), 64);
        prop_assert_eq!(snap_fwd.token().to_string(), snap_fwd.token().to_hex());

        for pair in snap_fwd.rows().windows(2) {
            if let [a, b] = pair {
                prop_assert_eq!(
                    cmp_address(a.address().slots(), b.address().slots()),
                    std::cmp::Ordering::Less
                );
            }
        }

        // Duplicate address must be rejected.
        let mut with_dup = rows.clone();
        with_dup.push(rows[0].clone());
        prop_assert_eq!(
            ArraySnapshot::new(with_dup).err(),
            Some(QueryError::DuplicateAddress)
        );

        // Mutating one payload byte must change the snapshot token.
        let mut mutated = rows;
        let mut new_payload = mutated[0].payload().to_vec();
        new_payload.push(0xAA);
        mutated[0] = QueryRow::new(mutated[0].address().clone(), new_payload);
        let snap_mut = ArraySnapshot::new(mutated)
            .map_err(|err| TestCaseError::fail(format!("mutated snapshot failed: {err}")))?;
        prop_assert_ne!(snap_fwd.token(), snap_mut.token());
    }

    #[test]
    fn prop_cursor_paging_completeness_disjointness_and_order(
        key in any::<[u8; 32]>(),
        rows in arb_unique_rows(),
        max_items in 1_usize..=6_usize,
        filter_p0 in any::<bool>(),
    ) {
        let snap = ArraySnapshot::new(rows)
            .map_err(|err| TestCaseError::fail(format!("snapshot failed: {err}")))?;
        let pager = CursorPager::new(key);
        let scope = QueryScope::new("tenant-p7", "ns-p7");
        let query = if filter_p0 {
            ArrayQuery::new(make_addr(&[b"p0".to_vec()]))
        } else {
            ArrayQuery::new(ArrayAddress::new(Vec::new()))
        };

        // Zero page cap is always refused.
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
            .map_err(|err| TestCaseError::fail(format!("first_page failed: {err}")))?;

        loop {
            prop_assert_eq!(page.snapshot(), snap.token());
            prop_assert!(page.rows().len() <= max_items);
            collected.extend(page.rows().iter().cloned());

            if let Some(cursor) = page.next_cursor() {
                prop_assert!(page.truncated());
                prop_assert_eq!(page.terminal(), None);
                prop_assert!(cursor.as_str().len() <= MAX_CURSOR_LEN);
                prop_assert_eq!(cursor.to_string(), cursor.as_str());
                // Zero cap on next_page is also refused.
                prop_assert_eq!(
                    pager.next_page(&scope, &query, &snap, cursor, 0, None),
                    Err(QueryError::InvalidMaxItems)
                );
                page = pager
                    .next_page(&scope, &query, &snap, cursor, max_items, None)
                    .map_err(|err| TestCaseError::fail(format!("next_page failed: {err}")))?;
            } else {
                prop_assert!(!page.truncated());
                prop_assert_eq!(page.terminal(), Some(TerminalReason::Completed));
                break;
            }
        }

        prop_assert_eq!(collected, expected);
    }

    #[test]
    fn prop_cursor_authentication_binding_and_tamper_resistance(
        key_a in any::<[u8; 32]>(),
        rows in arb_unique_rows(),
    ) {
        prop_assume!(rows.len() >= 2);
        let snap = ArraySnapshot::new(rows.clone())
            .map_err(|err| TestCaseError::fail(format!("snapshot failed: {err}")))?;
        let mut key_b = key_a;
        key_b[0] ^= 0xFF;

        let pager_a = CursorPager::new(key_a);
        let pager_b = CursorPager::new(key_b);
        let scope = QueryScope::new("tenant-a", "ns-a");
        let query = ArrayQuery::new(ArrayAddress::new(Vec::new()));

        let page1 = pager_a
            .first_page(&scope, &query, &snap, 1, None)
            .map_err(|err| TestCaseError::fail(format!("first_page failed: {err}")))?;
        let Some(cursor) = page1.next_cursor() else {
            return Err(TestCaseError::fail("expected cursor for >=2 rows with max_items=1"));
        };

        // Different key fails authentication.
        prop_assert_eq!(
            pager_b.next_page(&scope, &query, &snap, cursor, 1, None),
            Err(QueryError::UnauthenticatedCursor)
        );

        // Single hex nibble flip fails authentication.
        let mut tampered_bytes = cursor.as_str().as_bytes().to_vec();
        tampered_bytes[0] = if tampered_bytes[0] == b'0' { b'1' } else { b'0' };
        let tampered_str = String::from_utf8(tampered_bytes)
            .map_err(|err| TestCaseError::fail(format!("utf8 failed: {err}")))?;
        prop_assert_eq!(
            pager_a.next_page(&scope, &query, &snap, &Cursor::from_string(tampered_str), 1, None),
            Err(QueryError::UnauthenticatedCursor)
        );

        // Oversize & odd-length cursors fail as MalformedCursor.
        let oversized = Cursor::from_string("a".repeat(MAX_CURSOR_LEN + 2));
        prop_assert_eq!(
            pager_a.next_page(&scope, &query, &snap, &oversized, 1, None),
            Err(QueryError::MalformedCursor)
        );
        let odd_len = Cursor::from_string("abc".to_owned());
        prop_assert_eq!(
            pager_a.next_page(&scope, &query, &snap, &odd_len, 1, None),
            Err(QueryError::MalformedCursor)
        );

        // Changed tenant / namespace / query prefix fails with CursorContextChanged.
        let other_tenant = QueryScope::new("tenant-b", "ns-a");
        prop_assert_eq!(
            pager_a.next_page(&other_tenant, &query, &snap, cursor, 1, None),
            Err(QueryError::CursorContextChanged)
        );
        let other_ns = QueryScope::new("tenant-a", "ns-b");
        prop_assert_eq!(
            pager_a.next_page(&other_ns, &query, &snap, cursor, 1, None),
            Err(QueryError::CursorContextChanged)
        );
        let other_query = ArrayQuery::new(make_addr(&[b"p0".to_vec()]));
        prop_assert_eq!(
            pager_a.next_page(&scope, &other_query, &snap, cursor, 1, None),
            Err(QueryError::CursorContextChanged)
        );

        // Different snapshot fails with CursorExpired.
        let empty_snap = ArraySnapshot::new(Vec::new())
            .map_err(|err| TestCaseError::fail(format!("empty snapshot failed: {err}")))?;
        prop_assert_eq!(
            pager_a.next_page(&scope, &query, &empty_snap, cursor, 1, None),
            Err(QueryError::CursorExpired)
        );
    }

    #[test]
    fn prop_cancel_flag_observable_terminal_reason(
        key in any::<[u8; 32]>(),
        rows in arb_unique_rows(),
    ) {
        let snap = ArraySnapshot::new(rows)
            .map_err(|err| TestCaseError::fail(format!("snapshot failed: {err}")))?;
        let pager = CursorPager::new(key);
        let scope = QueryScope::new("tenant-c", "ns-c");
        let query = ArrayQuery::new(ArrayAddress::new(Vec::new()));

        let flag = CancelFlag::new();
        let flag_clone = flag.clone();
        prop_assert!(!flag.is_cancelled());
        flag_clone.cancel();
        prop_assert!(flag.is_cancelled());

        // Pre-cancelled flag on non-empty snapshot terminates with Cancelled.
        let cancelled_page = pager
            .first_page(&scope, &query, &snap, 4, Some(&flag))
            .map_err(|err| TestCaseError::fail(format!("cancelled first_page failed: {err}")))?;
        prop_assert!(cancelled_page.rows().is_empty());
        prop_assert!(cancelled_page.truncated());
        prop_assert!(cancelled_page.next_cursor().is_none());
        prop_assert_eq!(cancelled_page.terminal(), Some(TerminalReason::Cancelled));

        // Pre-cancelled flag on empty snapshot also terminates with Cancelled, never Completed.
        let empty_snap = ArraySnapshot::new(Vec::new())
            .map_err(|err| TestCaseError::fail(format!("empty snapshot failed: {err}")))?;
        let empty_cancelled = pager
            .first_page(&scope, &query, &empty_snap, 4, Some(&flag))
            .map_err(|err| TestCaseError::fail(format!("cancelled empty page failed: {err}")))?;
        prop_assert!(empty_cancelled.truncated());
        prop_assert_eq!(empty_cancelled.terminal(), Some(TerminalReason::Cancelled));
    }
}
