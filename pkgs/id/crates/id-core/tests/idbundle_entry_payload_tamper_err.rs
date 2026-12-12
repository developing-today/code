//! Integration oracle verifying that a single flipped bit in an entry's
//! payload fails `verify` with `IdBundleError::EntryDigestMismatch`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::idbundle::{IdBundleError, IdBundleV1};

#[test]
fn single_bit_payload_tamper_reports_entry_digest_mismatch() {
    let mut bundle = IdBundleV1::pack(
        "b-tamper",
        "alice",
        vec![
            (
                String::from("a.txt"),
                String::from("text/plain"),
                b"clean".to_vec(),
            ),
            (
                String::from("b.bin"),
                String::from("application/octet-stream"),
                vec![10, 20, 30],
            ),
        ],
    )
    .expect("pack");
    bundle.entries[1].bytes[2] ^= 0x01;

    match bundle.verify() {
        Err(IdBundleError::EntryDigestMismatch {
            name,
            expected,
            actual,
        }) => {
            assert_eq!(name, "b.bin");
            assert_ne!(expected, actual);
        }
        other => unreachable!("expected EntryDigestMismatch, got {other:?}"),
    }
}
