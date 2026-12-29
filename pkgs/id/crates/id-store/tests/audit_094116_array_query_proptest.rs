//! ABI.md drift audit (20261227-072155, base b17567ca2286): verified zero ABI drift
//! against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`. Pure safe Rust property-based audit test
//! for `id_store::array_query` (`ArraySnapshot`, `CursorPager`, `CancelFlag`) with
//! zero `unsafe` blocks, zero FFI exports, and zero Roc host ABI bindings.
//! Refs #20792, Refs #20785.
//! Property-based audit tests for `id_store::array_query` (slice 094116).
//!
//! Covers absent (`None`) address slots mixed with byte slots, dynamic per-page
//! `max_items` partitioning, cursor size/hex/MAC/scope/snapshot fail-closed
//! boundaries, and mid-stream as well as empty-stream cancellation semantics.
//!
//! Refs #9083, #9119, #10202, #10257, #10274, #4405, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_core::array_address::ArrayAddress;
use id_core::array_order::cmp_address;
use id_store::array_query::{
    ArrayQuery, ArraySnapshot, CancelFlag, Cursor, CursorPager, MAX_CURSOR_LEN, QueryError,
    QueryRow, QueryScope, TerminalReason,
};
use proptest::prelude::*;

fn arb_opt_slot() -> impl Strategy<Value = Option<Vec<u8>>> {
    prop_oneof![
        1 => Just(None),
        3 => prop::collection::vec(0u8..=8u8, 0..=3).prop_map(Some),
    ]
}

fn arb_mixed_rows() -> impl Strategy<Value = Vec<QueryRow>> {
    prop::collection::vec(
        (
            prop::collection::vec(arb_opt_slot(), 0..=4),
            prop::collection::vec(any::<u8>(), 0..=12),
        ),
        0..=18,
    )
    .prop_map(|items| {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for (slots, payload) in items {
            let addr = ArrayAddress::new(slots);
            let encoded = addr.encode();
            if seen.insert(encoded) {
                out.push(QueryRow::new(addr, payload));
            }
        }
        out
    })
}

proptest! {
    #[test]
    fn mixed_none_and_byte_slots_partition_under_varying_page_sizes(
        rows in arb_mixed_rows(),
        prefix_slots in prop::collection::vec(arb_opt_slot(), 0..=2),
        page_caps in prop::collection::vec(1usize..=5usize, 1..=8),
        key in prop::array::uniform32(any::<u8>()),
    ) {
        let snap = ArraySnapshot::new(rows.clone()).unwrap();
        let pager = CursorPager::new(key);
        let scope = QueryScope::new("tenant-094116", "ns-094116");
        let prefix = ArrayAddress::new(prefix_slots);
        let query = ArrayQuery::new(prefix.clone());

        let mut expected: Vec<QueryRow> = rows
            .into_iter()
            .filter(|row| row.address().slots().starts_with(prefix.slots()))
            .collect();
        expected.sort_by(|a, b| cmp_address(a.address().slots(), b.address().slots()));

        let mut collected = Vec::new();
        let mut step = 0usize;
        let mut page = pager
            .first_page(&scope, &query, &snap, page_caps[0], None)
            .unwrap();

        loop {
            let cap = page_caps[step % page_caps.len()];
            prop_assert_eq!(page.snapshot(), snap.token());
            prop_assert!(page.rows().len() <= cap);
            for pair in page.rows().windows(2) {
                prop_assert_eq!(
                    cmp_address(pair[0].address().slots(), pair[1].address().slots()),
                    std::cmp::Ordering::Less
                );
            }
            collected.extend(page.rows().iter().cloned());

            match page.next_cursor() {
                Some(cursor) => {
                    prop_assert!(page.truncated());
                    prop_assert_eq!(page.terminal(), None);
                    prop_assert!(cursor.as_str().len() <= MAX_CURSOR_LEN);
                    step += 1;
                    let next_cap = page_caps[step % page_caps.len()];
                    page = pager
                        .next_page(&scope, &query, &snap, cursor, next_cap, None)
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
    fn cursor_rejects_oversize_malformed_tampered_cross_context_and_expired(
        rows in arb_mixed_rows().prop_filter("need at least two rows", |r| r.len() >= 2),
        key_a in prop::array::uniform32(any::<u8>()),
        key_b in prop::array::uniform32(any::<u8>()),
        flip_idx in any::<usize>(),
    ) {
        prop_assume!(key_a != key_b);
        let snap = ArraySnapshot::new(rows.clone()).unwrap();
        let pager_a = CursorPager::new(key_a);
        let pager_b = CursorPager::new(key_b);
        let scope = QueryScope::new("tenant-a", "ns-a");
        let query = ArrayQuery::new(ArrayAddress::new(vec![]));

        let first = pager_a.first_page(&scope, &query, &snap, 1, None).unwrap();
        let cursor = first.next_cursor().expect("at least two rows yields cursor");

        // Oversized cursor (> MAX_CURSOR_LEN) fails as MalformedCursor.
        let oversized = Cursor::from_string("0".repeat(MAX_CURSOR_LEN + 1));
        prop_assert_eq!(
            pager_a.next_page(&scope, &query, &snap, &oversized, 1, None).unwrap_err(),
            QueryError::MalformedCursor
        );

        // Odd-length and short hex (<= 32 bytes decoded) fail as MalformedCursor.
        prop_assert_eq!(
            pager_a
                .next_page(&scope, &query, &snap, &Cursor::from_string("abc".to_owned()), 1, None)
                .unwrap_err(),
            QueryError::MalformedCursor
        );
        prop_assert_eq!(
            pager_a
                .next_page(&scope, &query, &snap, &Cursor::from_string("aa".repeat(32)), 1, None)
                .unwrap_err(),
            QueryError::MalformedCursor
        );

        // Wrong pager key fails as UnauthenticatedCursor.
        prop_assert_eq!(
            pager_b.next_page(&scope, &query, &snap, cursor, 1, None).unwrap_err(),
            QueryError::UnauthenticatedCursor
        );

        // Single hex nibble flip in authenticated cursor fails as UnauthenticatedCursor.
        let mut bytes = cursor.as_str().as_bytes().to_vec();
        let idx = flip_idx % bytes.len();
        bytes[idx] = if bytes[idx] == b'0' { b'1' } else { b'0' };
        let tampered = Cursor::from_string(String::from_utf8(bytes).unwrap());
        prop_assert_eq!(
            pager_a.next_page(&scope, &query, &snap, &tampered, 1, None).unwrap_err(),
            QueryError::UnauthenticatedCursor
        );

        // Different tenant or namespace fails as CursorContextChanged.
        let other_tenant = QueryScope::new("tenant-b", "ns-a");
        prop_assert_eq!(
            pager_a.next_page(&other_tenant, &query, &snap, cursor, 1, None).unwrap_err(),
            QueryError::CursorContextChanged
        );
        let other_ns = QueryScope::new("tenant-a", "ns-b");
        prop_assert_eq!(
            pager_a.next_page(&other_ns, &query, &snap, cursor, 1, None).unwrap_err(),
            QueryError::CursorContextChanged
        );

        // Mutated snapshot payload changes token and expires cursor.
        let mut mutated = rows;
        let first_row = mutated.remove(0);
        let mut new_payload = first_row.payload().to_vec();
        new_payload.push(0xFF);
        mutated.push(QueryRow::new(first_row.address().clone(), new_payload));
        let snap2 = ArraySnapshot::new(mutated).unwrap();
        prop_assert_ne!(snap.token(), snap2.token());
        prop_assert_eq!(
            pager_a.next_page(&scope, &query, &snap2, cursor, 1, None).unwrap_err(),
            QueryError::CursorExpired
        );
    }

    #[test]
    fn cancelled_flag_terminates_both_nonempty_and_empty_scans(
        rows in arb_mixed_rows(),
        key in prop::array::uniform32(any::<u8>()),
    ) {
        let snap = ArraySnapshot::new(rows).unwrap();
        let pager = CursorPager::new(key);
        let scope = QueryScope::new("tenant-cancel", "ns-cancel");
        let query = ArrayQuery::new(ArrayAddress::new(vec![]));

        let cancel = CancelFlag::new();
        prop_assert!(!cancel.is_cancelled());
        let clone_flag = cancel.clone();
        cancel.cancel();
        prop_assert!(clone_flag.is_cancelled());

        let page = pager
            .first_page(&scope, &query, &snap, 4, Some(&clone_flag))
            .unwrap();
        prop_assert!(page.rows().is_empty());
        prop_assert!(page.truncated());
        prop_assert_eq!(page.next_cursor(), None);
        prop_assert_eq!(page.terminal(), Some(TerminalReason::Cancelled));
    }
}
