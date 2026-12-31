//! Property-based audit tests for [`id_store::array_query`]
//! (`Refs #10274`, `Refs #9119`, `Refs #4405`).
//!
//! Strictly additive integration tests covering `ArraySnapshot` sorting,
//! duplicate rejection, and permutation-invariant `SnapshotToken` digests;
//! complete `CursorPager` paging reconstruction across arbitrary `max_items`;
//! cursor authentication, context/snapshot binding, and malformed/oversized
//! rejection; and observable `CancelFlag` termination.

use std::collections::BTreeSet;

use id_core::array_address::ArrayAddress;
use id_core::array_order::cmp_address;
use id_store::array_query::{
    ArrayQuery, ArraySnapshot, CancelFlag, Cursor, CursorPager, MAX_CURSOR_LEN, QueryError,
    QueryRow, QueryScope, SORT_PROFILE, TerminalReason,
};
use proptest::prelude::*;

fn slot_strategy() -> impl Strategy<Value = Option<Vec<u8>>> {
    prop::option::of(prop::collection::vec(any::<u8>(), 0..=4))
}

fn address_strategy() -> impl Strategy<Value = ArrayAddress> {
    prop::collection::vec(slot_strategy(), 0..=3).prop_map(ArrayAddress::new)
}

fn unique_rows_strategy(min_len: usize, max_len: usize) -> impl Strategy<Value = Vec<QueryRow>> {
    prop::collection::vec(
        (
            address_strategy(),
            prop::collection::vec(any::<u8>(), 0..=16),
        ),
        min_len..=max_len,
    )
    .prop_map(|pairs| {
        let mut seen = BTreeSet::new();
        pairs
            .into_iter()
            .filter(|(addr, _)| seen.insert(addr.encode()))
            .map(|(addr, payload)| QueryRow::new(addr, payload))
            .collect()
    })
}

fn flip_first_hex_char(s: &str) -> String {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return String::from("0");
    };
    let flipped = if first == '0' { '1' } else { '0' };
    let mut out = String::with_capacity(s.len());
    out.push(flipped);
    out.push_str(chars.as_str());
    out
}

#[test]
fn constants_and_query_error_display_are_well_formed() {
    assert_eq!(SORT_PROFILE, "address-asc/v1");
    assert_eq!(MAX_CURSOR_LEN, 32_768);
    assert_eq!(
        format!("{}", QueryError::CursorContextChanged),
        "cursor_context_changed"
    );
    assert_eq!(format!("{}", QueryError::CursorExpired), "cursor_expired");

    for err in [
        QueryError::InvalidMaxItems,
        QueryError::DuplicateAddress,
        QueryError::MalformedCursor,
        QueryError::UnauthenticatedCursor,
        QueryError::CursorContextChanged,
        QueryError::CursorExpired,
        QueryError::CursorEncode,
    ] {
        assert!(!format!("{err}").is_empty());
    }
}

proptest! {
    #[test]
    fn snapshot_sorts_canonically_is_permutation_invariant_and_rejects_duplicates(
        rows in unique_rows_strategy(1, 14),
    ) {
        let mut reversed = rows.clone();
        reversed.reverse();

        let Ok(snap_fwd) = ArraySnapshot::new(rows.clone()) else {
            return Err(TestCaseError::fail("unique rows must construct ArraySnapshot"));
        };
        let Ok(snap_rev) = ArraySnapshot::new(reversed) else {
            return Err(TestCaseError::fail("reversed unique rows must construct ArraySnapshot"));
        };

        prop_assert_eq!(snap_fwd.len(), rows.len());
        prop_assert!(!snap_fwd.is_empty());
        prop_assert_eq!(snap_fwd.token(), snap_rev.token());
        prop_assert_eq!(snap_fwd.rows(), snap_rev.rows());

        let hex = snap_fwd.token().to_hex();
        prop_assert_eq!(hex.len(), 64);
        prop_assert_eq!(&hex, &format!("{}", snap_fwd.token()));
        prop_assert!(
            hex.bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        );

        for (prev, next) in snap_fwd.rows().iter().zip(snap_fwd.rows().iter().skip(1)) {
            prop_assert_eq!(
                cmp_address(prev.address().slots(), next.address().slots()),
                std::cmp::Ordering::Less
            );
        }

        // Adding a duplicate address must fail with DuplicateAddress.
        let first_address = rows.first().map(|first| first.address().clone());
        if let Some(first_address) = first_address {
            let mut with_dup = rows;
            with_dup.push(QueryRow::new(first_address, vec![0xAA]));
            prop_assert_eq!(
                ArraySnapshot::new(with_dup).err(),
                Some(QueryError::DuplicateAddress)
            );
        }
    }

    #[test]
    fn paging_reconstructs_exact_matching_rows_across_max_items(
        key in any::<[u8; 32]>(),
        rows in unique_rows_strategy(0, 18),
        prefix_slot in prop::option::of(slot_strategy()),
        max_items in 1usize..=6,
    ) {
        let Ok(snapshot) = ArraySnapshot::new(rows) else {
            return Err(TestCaseError::fail("unique rows must construct ArraySnapshot"));
        };
        let prefix = match prefix_slot {
            None => ArrayAddress::empty(),
            Some(slot) => ArrayAddress::new(vec![slot]),
        };
        let query = ArrayQuery::new(prefix.clone());
        let scope = QueryScope::new("tenant-a", "ns-a");
        let pager = CursorPager::new(key);

        let expected: Vec<QueryRow> = snapshot
            .rows()
            .iter()
            .filter(|row| row.address().slots().starts_with(prefix.slots()))
            .cloned()
            .collect();

        let mut collected = Vec::new();
        let Ok(mut page) = pager.first_page(&scope, &query, &snapshot, max_items, None) else {
            return Err(TestCaseError::fail("first_page must succeed for max_items >= 1"));
        };

        loop {
            prop_assert_eq!(page.snapshot(), snapshot.token());
            prop_assert!(page.rows().len() <= max_items);
            collected.extend_from_slice(page.rows());

            match page.terminal() {
                Some(TerminalReason::Completed) => {
                    prop_assert!(!page.truncated());
                    prop_assert!(page.next_cursor().is_none());
                    break;
                }
                Some(TerminalReason::Cancelled) => {
                    return Err(TestCaseError::fail("unexpected cancellation with None flag"));
                }
                None => {
                    prop_assert!(page.truncated());
                    prop_assert_eq!(page.rows().len(), max_items);
                    let Some(cursor) = page.next_cursor().cloned() else {
                        return Err(TestCaseError::fail("non-terminal page must carry next_cursor"));
                    };
                    prop_assert!(cursor.as_str().len() <= MAX_CURSOR_LEN);
                    let Ok(next) =
                        pager.next_page(&scope, &query, &snapshot, &cursor, max_items, None)
                    else {
                        return Err(TestCaseError::fail("valid next_page must succeed"));
                    };
                    page = next;
                }
            }
        }

        prop_assert_eq!(collected, expected);
    }

    #[test]
    fn cursor_enforces_key_context_and_snapshot_binding(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        rows in unique_rows_strategy(2, 6),
    ) {
        prop_assume!(rows.len() >= 2);
        prop_assume!(key_a != key_b);

        let Ok(snapshot) = ArraySnapshot::new(rows.clone()) else {
            return Err(TestCaseError::fail("unique rows must construct ArraySnapshot"));
        };
        let scope = QueryScope::new("tenant-1", "ns-1");
        let query = ArrayQuery::new(ArrayAddress::empty());
        let pager_a = CursorPager::new(key_a);
        let pager_b = CursorPager::new(key_b);

        // Zero max_items is always refused.
        prop_assert_eq!(
            pager_a.first_page(&scope, &query, &snapshot, 0, None),
            Err(QueryError::InvalidMaxItems)
        );

        let Ok(first) = pager_a.first_page(&scope, &query, &snapshot, 1, None) else {
            return Err(TestCaseError::fail("first_page(max_items=1) must succeed"));
        };
        let Some(cursor) = first.next_cursor().cloned() else {
            return Err(TestCaseError::fail("2+ rows with max_items=1 must return cursor"));
        };

        // Zero max_items on next_page is refused before cursor checks.
        prop_assert_eq!(
            pager_a.next_page(&scope, &query, &snapshot, &cursor, 0, None),
            Err(QueryError::InvalidMaxItems)
        );

        // Different pager key -> UnauthenticatedCursor.
        prop_assert_eq!(
            pager_b.next_page(&scope, &query, &snapshot, &cursor, 1, None),
            Err(QueryError::UnauthenticatedCursor)
        );

        // Tampered hex character -> UnauthenticatedCursor.
        let tampered = Cursor::from_string(flip_first_hex_char(cursor.as_str()));
        prop_assert_eq!(
            pager_a.next_page(&scope, &query, &snapshot, &tampered, 1, None),
            Err(QueryError::UnauthenticatedCursor)
        );

        // Changed tenant, namespace, or query -> CursorContextChanged.
        let other_tenant = QueryScope::new("tenant-2", "ns-1");
        prop_assert_eq!(
            pager_a.next_page(&other_tenant, &query, &snapshot, &cursor, 1, None),
            Err(QueryError::CursorContextChanged)
        );
        let other_ns = QueryScope::new("tenant-1", "ns-2");
        prop_assert_eq!(
            pager_a.next_page(&other_ns, &query, &snapshot, &cursor, 1, None),
            Err(QueryError::CursorContextChanged)
        );
        let other_query = ArrayQuery::new(ArrayAddress::new(vec![Some(vec![0xFF])]));
        prop_assert_eq!(
            pager_a.next_page(&scope, &other_query, &snapshot, &cursor, 1, None),
            Err(QueryError::CursorContextChanged)
        );

        // Mutated snapshot -> CursorExpired.
        let mut mutated_rows = rows;
        if let Some(first_row) = mutated_rows.first_mut() {
            let mut payload = first_row.payload().to_vec();
            payload.push(0x55);
            *first_row = QueryRow::new(first_row.address().clone(), payload);
        }
        let Ok(other_snapshot) = ArraySnapshot::new(mutated_rows) else {
            return Err(TestCaseError::fail("mutated rows must construct ArraySnapshot"));
        };
        prop_assert_eq!(
            pager_a.next_page(&scope, &query, &other_snapshot, &cursor, 1, None),
            Err(QueryError::CursorExpired)
        );
    }

    #[test]
    fn malformed_and_oversized_cursors_are_rejected(
        key in any::<[u8; 32]>(),
        bad_cursor in prop_oneof![
            "[g-zG-Z!@#]{1,32}",
            "[0-9a-f]{1,64}".prop_filter("odd length or <= 32 bytes", |s| {
                s.len() % 2 == 1 || s.len() <= 64
            }),
            Just("a".repeat(MAX_CURSOR_LEN + 2)),
        ],
    ) {
        let Ok(snapshot) = ArraySnapshot::new(Vec::new()) else {
            return Err(TestCaseError::fail("empty snapshot must succeed"));
        };
        let scope = QueryScope::new("tenant", "ns");
        let query = ArrayQuery::new(ArrayAddress::empty());
        let pager = CursorPager::new(key);
        let cursor = Cursor::from_string(bad_cursor);

        prop_assert_eq!(
            pager.next_page(&scope, &query, &snapshot, &cursor, 1, None),
            Err(QueryError::MalformedCursor)
        );
    }

    #[test]
    fn cancel_flag_terminates_stream_with_cancelled_reason(
        key in any::<[u8; 32]>(),
        rows in unique_rows_strategy(0, 8),
        max_items in 1usize..=5,
    ) {
        let Ok(snapshot) = ArraySnapshot::new(rows) else {
            return Err(TestCaseError::fail("unique rows must construct ArraySnapshot"));
        };
        let scope = QueryScope::new("tenant", "ns");
        let query = ArrayQuery::new(ArrayAddress::empty());
        let pager = CursorPager::new(key);
        let cancel = CancelFlag::new();
        prop_assert!(!cancel.is_cancelled());
        cancel.cancel();
        prop_assert!(cancel.is_cancelled());

        let Ok(page) = pager.first_page(&scope, &query, &snapshot, max_items, Some(&cancel)) else {
            return Err(TestCaseError::fail("cancelled first_page must return Ok(ResultPage)"));
        };
        prop_assert!(page.rows().is_empty());
        prop_assert!(page.truncated());
        prop_assert!(page.next_cursor().is_none());
        prop_assert_eq!(page.terminal(), Some(TerminalReason::Cancelled));
        prop_assert_eq!(page.snapshot(), snapshot.token());
    }
}
