//! Property-based audit tests for [`id_store::array_query`]
//! (`Refs #10274`, `Refs #9119`, `Refs #4405`).
//!
//! Run slug: `id-store-audit-array-query-20270101-133557-v1`
//!
//! Strictly additive, file-disjoint integration tests verifying:
//! - `SnapshotToken` mutation sensitivity, hex formatting, and permutation invariance
//! - Variable-`max_items` streaming pagination equivalence and strict order
//! - Pre-binding MAC authentication precedence and hex-case acceptance rules
//! - `MAX_CURSOR_LEN` enforcement on both issuing (`CursorEncode`) and accepting paths
//! - `CancelFlag` clone aliasing and `InvalidMaxItems` precedence

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::cmp::Ordering;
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
    .prop_map(move |pairs| {
        let mut seen = BTreeSet::new();
        let mut rows: Vec<QueryRow> = pairs
            .into_iter()
            .filter(|(addr, _)| seen.insert(addr.encode()))
            .map(|(addr, payload)| QueryRow::new(addr, payload))
            .collect();
        // Deduplication can shrink the row count below `min_len` (e.g. two
        // generated pairs with one address leave a single row, whose first
        // page is complete and carries no continuation cursor). Pad with
        // synthetic unique addresses so `min_len` is a floor on unique rows.
        let mut pad = 0_u16;
        while rows.len() < min_len {
            let addr = ArrayAddress::new(vec![Some(pad.to_be_bytes().to_vec())]);
            if seen.insert(addr.encode()) {
                rows.push(QueryRow::new(addr, Vec::new()));
            }
            pad = pad.saturating_add(1);
        }
        rows
    })
}

fn flip_hex_byte_at(hex: &str, byte_idx: usize) -> Option<String> {
    let char_idx = byte_idx.checked_mul(2)?;
    let bytes = hex.as_bytes();
    if char_idx >= bytes.len() {
        return None;
    }
    let mut out = hex.to_owned();
    let replacement = if bytes[char_idx] == b'0' { '1' } else { '0' };
    out.replace_range(char_idx..=char_idx, replacement.encode_utf8(&mut [0; 4]));
    Some(out)
}

fn decode_hex_pair(hi: u8, lo: u8) -> Option<u8> {
    let nibble = |b: u8| -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b.checked_sub(b'0')?),
            b'a'..=b'f' => Some(b.checked_sub(b'a')?.checked_add(10)?),
            b'A'..=b'F' => Some(b.checked_sub(b'A')?.checked_add(10)?),
            _ => None,
        }
    };
    Some((nibble(hi)? << 4) | nibble(lo)?)
}

#[test]
fn cursor_constants_accessors_and_error_display() {
    assert_eq!(SORT_PROFILE, "address-asc/v1");
    assert_eq!(MAX_CURSOR_LEN, 32_768);

    let scope = QueryScope::new("tenant-a", "ns-1");
    assert_eq!(scope.tenant(), "tenant-a");
    assert_eq!(scope.namespace(), "ns-1");

    let prefix = ArrayAddress::new(vec![Some(vec![1, 2])]);
    let query = ArrayQuery::new(prefix.clone());
    assert_eq!(query.prefix(), &prefix);

    let row = QueryRow::new(prefix.clone(), vec![9, 8, 7]);
    assert_eq!(row.address(), &prefix);
    assert_eq!(row.payload(), &[9, 8, 7]);

    let cursor = Cursor::from_string(String::from("deadbeef"));
    assert_eq!(cursor.as_str(), "deadbeef");
    assert_eq!(format!("{cursor}"), "deadbeef");

    let cases = [
        (QueryError::InvalidMaxItems, "max_items must be at least 1"),
        (
            QueryError::DuplicateAddress,
            "snapshot rows contain a duplicate address",
        ),
        (QueryError::MalformedCursor, "cursor is malformed"),
        (
            QueryError::UnauthenticatedCursor,
            "cursor authentication failed",
        ),
        (QueryError::CursorContextChanged, "cursor_context_changed"),
        (QueryError::CursorExpired, "cursor_expired"),
        (QueryError::CursorEncode, "cursor encoding failed"),
    ];
    for (err, expected) in cases {
        assert_eq!(format!("{err}"), expected);
    }
}

#[test]
fn oversized_scope_refuses_to_issue_unacceptable_cursor() {
    let pager = CursorPager::new([0x42; 32]);
    let big_tenant = "t".repeat(MAX_CURSOR_LEN);
    let scope = QueryScope::new(big_tenant, "ns");
    let query = ArrayQuery::new(ArrayAddress::new(vec![]));
    let r1 = QueryRow::new(ArrayAddress::new(vec![Some(vec![1])]), vec![1]);
    let r2 = QueryRow::new(ArrayAddress::new(vec![Some(vec![2])]), vec![2]);
    let snapshot_res = ArraySnapshot::new(vec![r1, r2]);
    assert!(snapshot_res.is_ok());
    if let Ok(snapshot) = snapshot_res {
        let res = pager.first_page(&scope, &query, &snapshot, 1, None);
        assert_eq!(res, Err(QueryError::CursorEncode));
    }
}

#[test]
fn cancel_flag_clone_aliases_and_invalid_max_items_precedes_cancel() {
    let flag = CancelFlag::new();
    let alias = flag.clone();
    assert!(!flag.is_cancelled());
    assert!(!alias.is_cancelled());
    alias.cancel();
    assert!(flag.is_cancelled());
    assert!(alias.is_cancelled());

    let pager = CursorPager::new([0x11; 32]);
    let scope = QueryScope::new("t", "n");
    let query = ArrayQuery::new(ArrayAddress::new(vec![]));
    let snapshot_res = ArraySnapshot::new(vec![]);
    assert!(snapshot_res.is_ok());
    if let Ok(snapshot) = snapshot_res {
        let zero_err = pager.first_page(&scope, &query, &snapshot, 0, Some(&flag));
        assert_eq!(zero_err, Err(QueryError::InvalidMaxItems));

        let cancelled = pager.first_page(&scope, &query, &snapshot, 4, Some(&flag));
        assert!(cancelled.is_ok());
        if let Ok(page) = cancelled {
            assert!(page.rows().is_empty());
            assert!(page.truncated());
            assert!(page.next_cursor().is_none());
            assert_eq!(page.terminal(), Some(TerminalReason::Cancelled));
        }
    }
}

proptest! {
    #[test]
    fn snapshot_token_hex_matches_bytes_and_is_sensitive_to_payload_mutation(
        rows in unique_rows_strategy(1, 20),
        target_idx in any::<usize>(),
        flip_byte in any::<u8>(),
    ) {
        let snapshot = ArraySnapshot::new(rows.clone())
            .map_err(|err| TestCaseError::fail(format!("unexpected snapshot error: {err}")))?;
        let hex = snapshot.token().to_hex();
        prop_assert_eq!(hex.len(), 64);
        prop_assert_eq!(format!("{}", snapshot.token()), hex.clone());
        prop_assert!(hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));

        let mut decoded = [0_u8; 32];
        for (i, pair) in hex.as_bytes().as_chunks::<2>().0.iter().enumerate() {
            let byte = decode_hex_pair(pair[0], pair[1])
                .ok_or_else(|| TestCaseError::fail("token hex did not decode"))?;
            if let Some(slot) = decoded.get_mut(i) {
                *slot = byte;
            }
        }
        let token = snapshot.token();
        prop_assert_eq!(&decoded, token.as_bytes());

        // Reversed input order must yield identical rows and token.
        let mut reversed = rows.clone();
        reversed.reverse();
        let rev_snapshot = ArraySnapshot::new(reversed)
            .map_err(|err| TestCaseError::fail(format!("unexpected rev snapshot error: {err}")))?;
        prop_assert_eq!(snapshot.token(), rev_snapshot.token());
        prop_assert_eq!(snapshot.rows(), rev_snapshot.rows());

        // Mutating one row's payload must change the SnapshotToken.
        let idx = target_idx % rows.len();
        let mut mutated = rows;
        let orig = &mutated[idx];
        let mut new_payload = orig.payload().to_vec();
        if let Some(first) = new_payload.first_mut() {
            *first ^= flip_byte.max(1);
        } else {
            new_payload.push(flip_byte);
        }
        mutated[idx] = QueryRow::new(orig.address().clone(), new_payload);
        let mut_snapshot = ArraySnapshot::new(mutated)
            .map_err(|err| TestCaseError::fail(format!("unexpected mutated snapshot error: {err}")))?;
        prop_assert_ne!(snapshot.token(), mut_snapshot.token());
    }

    #[test]
    fn variable_page_sizes_reconstruct_exact_ordered_prefix_stream(
        rows in unique_rows_strategy(0, 32),
        prefix in prop::collection::vec(slot_strategy(), 0..=2).prop_map(ArrayAddress::new),
        page_sizes in prop::collection::vec(1_usize..=5, 1..=8),
        key in any::<[u8; 32]>(),
    ) {
        let snapshot = ArraySnapshot::new(rows)
            .map_err(|err| TestCaseError::fail(format!("unexpected snapshot error: {err}")))?;
        let pager = CursorPager::new(key);
        let scope = QueryScope::new("tenant-var", "ns-var");
        let query = ArrayQuery::new(prefix.clone());

        let expected: Vec<QueryRow> = snapshot
            .rows()
            .iter()
            .filter(|r| r.address().slots().starts_with(prefix.slots()))
            .cloned()
            .collect();

        let mut collected = Vec::new();
        let mut step = 0_usize;
        let first_cap = page_sizes[step % page_sizes.len()];
        let mut page = pager
            .first_page(&scope, &query, &snapshot, first_cap, None)
            .map_err(|err| TestCaseError::fail(format!("first_page failed: {err}")))?;

        loop {
            prop_assert_eq!(page.snapshot(), snapshot.token());
            prop_assert!(page.rows().len() <= page_sizes[step % page_sizes.len()]);
            for pair in page.rows().windows(2) {
                if let [a, b] = pair {
                    prop_assert_eq!(
                        cmp_address(a.address().slots(), b.address().slots()),
                        Ordering::Less
                    );
                }
            }
            collected.extend(page.rows().iter().cloned());

            if let Some(cursor) = page.next_cursor() {
                prop_assert!(page.truncated());
                prop_assert_eq!(page.terminal(), None);
                prop_assert!(cursor.as_str().len() <= MAX_CURSOR_LEN);

                // Uppercase hex variant of a valid cursor must still verify cleanly.
                let upper = Cursor::from_string(cursor.as_str().to_ascii_uppercase());
                step = step.saturating_add(1);
                let next_cap = page_sizes[step % page_sizes.len()];
                page = pager
                    .next_page(&scope, &query, &snapshot, &upper, next_cap, None)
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
    fn mac_authentication_precedes_context_and_snapshot_checks(
        rows in unique_rows_strategy(2, 12),
        key_a in any::<[u8; 32]>(),
        key_delta in any::<u8>(),
        flip_idx in any::<usize>(),
    ) {
        let mut key_b = key_a;
        key_b[0] ^= key_delta.max(1);

        let snapshot = ArraySnapshot::new(rows)
            .map_err(|err| TestCaseError::fail(format!("unexpected snapshot error: {err}")))?;
        let other_snapshot = ArraySnapshot::new(vec![])
            .map_err(|err| TestCaseError::fail(format!("unexpected empty snapshot error: {err}")))?;
        let pager_a = CursorPager::new(key_a);
        let pager_b = CursorPager::new(key_b);
        let scope_a = QueryScope::new("tenant-a", "ns-a");
        let scope_b = QueryScope::new("tenant-b", "ns-b");
        let query = ArrayQuery::new(ArrayAddress::new(vec![]));

        let page = pager_a
            .first_page(&scope_a, &query, &snapshot, 1, None)
            .map_err(|err| TestCaseError::fail(format!("first_page failed: {err}")))?;
        let cursor = page
            .next_cursor()
            .cloned()
            .ok_or_else(|| TestCaseError::fail("expected continuation cursor"))?;

        // Wrong key must fail authentication BEFORE reading scope or snapshot.
        let wrong_key = pager_b.next_page(&scope_b, &query, &other_snapshot, &cursor, 1, None);
        prop_assert_eq!(wrong_key, Err(QueryError::UnauthenticatedCursor));

        // Single-byte flip anywhere in the sealed cursor fails authentication.
        let byte_count = cursor.as_str().len() / 2;
        if byte_count > 0 {
            let flipped = flip_hex_byte_at(cursor.as_str(), flip_idx % byte_count)
                .ok_or_else(|| TestCaseError::fail("flip index out of range"))?;
            let tampered = Cursor::from_string(flipped);
            let tamper_err = pager_a.next_page(&scope_b, &query, &other_snapshot, &tampered, 1, None);
            prop_assert_eq!(tamper_err, Err(QueryError::UnauthenticatedCursor));
        }

        // Right key, wrong scope -> CursorContextChanged (precedes snapshot check).
        let ctx_err = pager_a.next_page(&scope_b, &query, &other_snapshot, &cursor, 1, None);
        prop_assert_eq!(ctx_err, Err(QueryError::CursorContextChanged));

        // Right key, right scope, different snapshot -> CursorExpired.
        let exp_err = pager_a.next_page(&scope_a, &query, &other_snapshot, &cursor, 1, None);
        prop_assert_eq!(exp_err, Err(QueryError::CursorExpired));

        // Malformed boundaries: oversized, odd-length, non-hex, too-short.
        let oversized = Cursor::from_string("a".repeat(MAX_CURSOR_LEN + 2));
        prop_assert_eq!(
            pager_a.next_page(&scope_a, &query, &snapshot, &oversized, 1, None),
            Err(QueryError::MalformedCursor)
        );
        let odd_len = Cursor::from_string(String::from("abc"));
        prop_assert_eq!(
            pager_a.next_page(&scope_a, &query, &snapshot, &odd_len, 1, None),
            Err(QueryError::MalformedCursor)
        );
        let non_hex = Cursor::from_string(String::from("zz"));
        prop_assert_eq!(
            pager_a.next_page(&scope_a, &query, &snapshot, &non_hex, 1, None),
            Err(QueryError::MalformedCursor)
        );
        let too_short = Cursor::from_string("00".repeat(32));
        prop_assert_eq!(
            pager_a.next_page(&scope_a, &query, &snapshot, &too_short, 1, None),
            Err(QueryError::MalformedCursor)
        );
    }
}
