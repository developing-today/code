//! Spec-derived test table: Typed lexicographic ordering for array addresses (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/array_order.rs` (Slice A9118-array-order, #10202).
//!
//! - `cmp_slot`: null (`None`) sorts before any bytes slot (`Some`); two bytes
//!   slots compare unsigned lexicographically (`Some([])` is distinct from
//!   `None` and is the smallest bytes value).
//! - `cmp_bytes`: first differing byte decides as unsigned `u8` (`0x7f < 0x80`);
//!   strict prefix sorts before its extension.
//! - `cmp_address`: compares slotwise under `cmp_slot`; when all shared slots
//!   are equal, the shorter address sorts first. Matches `Ord` of
//!   `Vec<Option<Vec<u8>>>`.
//!
//! Coverage statement: covers `cmp_bytes`, `cmp_slot`, `cmp_address`, strict
//! total-order laws (reflexivity, antisymmetry, transitivity across ordered
//! chains), unsigned high-bit boundaries, null-vs-empty-bytes separation, and
//! parity with `Vec<Option<Vec<u8>>>::cmp`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cmp::Ordering;

use id_core::array_order::{cmp_address, cmp_bytes, cmp_slot};

#[test]
fn array_order_cmp_bytes_total_order_table() {
    let ascending: &[(&str, &[u8])] = &[
        ("empty", b""),
        ("0x00", &[0x00]),
        ("0x00 0x00", &[0x00, 0x00]),
        ("0x00 0x01", &[0x00, 0x01]),
        ("0x01", &[0x01]),
        ("0x7f", &[0x7f]),
        ("0x80 (unsigned > 0x7f)", &[0x80]),
        ("0xff", &[0xff]),
        ("0xff 0x00", &[0xff, 0x00]),
        ("0xff 0xff", &[0xff, 0xff]),
    ];

    for (i, &(na, a)) in ascending.iter().enumerate() {
        assert_eq!(cmp_bytes(a, a), Ordering::Equal, "reflexive {na}");
        for &(nb, b) in &ascending[i + 1..] {
            assert_eq!(cmp_bytes(a, b), Ordering::Less, "expected {na} < {nb}");
            assert_eq!(cmp_bytes(b, a), Ordering::Greater, "expected {nb} > {na}");
        }
    }
}

#[test]
fn array_order_cmp_slot_null_vs_bytes_table() {
    let ascending: &[(&str, Option<Vec<u8>>)] = &[
        ("None (null slot)", None),
        ("Some([]) (empty bytes > null)", Some(vec![])),
        ("Some([0x00])", Some(vec![0x00])),
        ("Some([0x00, 0x00])", Some(vec![0x00, 0x00])),
        ("Some([0x7f])", Some(vec![0x7f])),
        ("Some([0x80])", Some(vec![0x80])),
        ("Some([0xff])", Some(vec![0xff])),
    ];

    for (i, (na, a)) in ascending.iter().enumerate() {
        assert_eq!(
            cmp_slot(a.as_ref(), a.as_ref()),
            Ordering::Equal,
            "reflexive {na}"
        );
        for (nb, b) in &ascending[i + 1..] {
            assert_eq!(
                cmp_slot(a.as_ref(), b.as_ref()),
                Ordering::Less,
                "expected {na} < {nb}"
            );
            assert_eq!(
                cmp_slot(b.as_ref(), a.as_ref()),
                Ordering::Greater,
                "expected {nb} > {na}"
            );
        }
    }
}

#[test]
fn array_order_cmp_address_and_vec_ord_parity_table() {
    let ascending: &[(&str, Vec<Option<Vec<u8>>>)] = &[
        ("[]", vec![]),
        ("[None]", vec![None]),
        ("[None, None]", vec![None, None]),
        ("[None, Some([])]", vec![None, Some(vec![])]),
        ("[None, Some([0x00])]", vec![None, Some(vec![0x00])]),
        ("[Some([])]", vec![Some(vec![])]),
        ("[Some([]), None]", vec![Some(vec![]), None]),
        ("[Some([0x01])]", vec![Some(vec![0x01])]),
        ("[Some([0x01]), None]", vec![Some(vec![0x01]), None]),
        (
            "[Some([0x01]), Some([])]",
            vec![Some(vec![0x01]), Some(vec![])],
        ),
        (
            "[Some([0x01]), Some([0xff])]",
            vec![Some(vec![0x01]), Some(vec![0xff])],
        ),
        ("[Some([0x02])]", vec![Some(vec![0x02])]),
    ];

    for (i, (na, a)) in ascending.iter().enumerate() {
        assert_eq!(cmp_address(a, a), Ordering::Equal, "reflexive {na}");
        assert_eq!(cmp_address(a, a), a.cmp(a), "parity reflexive {na}");
        for (nb, b) in &ascending[i + 1..] {
            assert_eq!(cmp_address(a, b), Ordering::Less, "expected {na} < {nb}");
            assert_eq!(cmp_address(b, a), Ordering::Greater, "expected {nb} > {na}");
            assert_eq!(cmp_address(a, b), a.cmp(b), "Vec Ord parity {na} vs {nb}");
        }
    }
}
