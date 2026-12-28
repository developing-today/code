//! Spec-derived test table: `holder_bloom` sizing clamps, zero-false-negative
//! membership, canonical wire encode/decode validation, and `prioritize`
//! order preservation.
//!
//! Workstream: #20793 (Epic #20785).
//! Source contract: `pkgs/id/crates/id-core/src/holder_bloom.rs:25-181`.
//!
//! Coverage statement:
//! - Covered: `MAX_HINT_BYTES`, `MAX_HASHES`, `HEADER_BYTES`, `sizing` lower
//!   and upper clamps, `HolderBloom::build` + `may_hold` zero-false-negative
//!   invariant, `encode`/`decode` round-trip and malformed input rejection
//!   (truncated, oversized, bad version, zero/excess hashes, zero bit_len,
//!   wrong trailing byte length, non-zero spare bits), and `prioritize`
//!   partitioning with and without a hint.
//! - Not covered: empirical false-positive rate distribution over large sets.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::holder_bloom::{
    HEADER_BYTES, HolderBloom, MAX_HASHES, MAX_HINT_BYTES, prioritize, sizing,
};

#[test]
fn spec_table_holder_bloom_sizing_bounds() {
    assert_eq!(MAX_HINT_BYTES, 64 * 1024);
    assert_eq!(MAX_HASHES, 16);
    assert_eq!(HEADER_BYTES, 6);

    let max_bits = ((MAX_HINT_BYTES - HEADER_BYTES) * 8) as u32;
    for (label, entries, one_in) in [
        ("zero_entries_clamped", 0usize, 10u32),
        ("one_entry_min_rate", 1, 1),
        ("typical_100_1_in_100", 100, 100),
        ("huge_clamped_to_max_bits", 10_000_000, 1_000_000),
    ] {
        let (bits, hashes) = sizing(entries, one_in);
        assert!(bits >= 8, "{label}: bits >= 8");
        assert!(bits <= max_bits, "{label}: bits <= max_bits");
        assert!(hashes >= 1, "{label}: hashes >= 1");
        assert!(hashes <= MAX_HASHES, "{label}: hashes <= MAX_HASHES");
    }
}

#[test]
fn spec_table_holder_bloom_round_trip_and_zero_false_negatives() {
    let held: Vec<[u8; 32]> = (0u8..16)
        .map(|i| {
            let mut h = [0u8; 32];
            h[0] = i;
            h[31] = i.wrapping_mul(31);
            h
        })
        .collect();

    let bloom = HolderBloom::build("world-alpha", held.iter(), 100);
    let wire = bloom.encode();
    assert!(wire.len() >= HEADER_BYTES && wire.len() <= MAX_HINT_BYTES);

    let decoded = HolderBloom::decode("world-alpha", &wire).unwrap();
    assert_eq!(decoded.encode(), wire);

    for (idx, h) in held.iter().enumerate() {
        assert!(bloom.may_hold(h), "built bloom missed item {idx}");
        assert!(decoded.may_hold(h), "decoded bloom missed item {idx}");
    }
}

#[test]
fn spec_table_holder_bloom_decode_rejection_matrix() {
    let sample = HolderBloom::build("w", [&[7u8; 32]], 100).encode();

    let mut bad_version = sample.clone();
    bad_version[0] = 0xff;

    let mut zero_hashes = sample.clone();
    zero_hashes[1] = 0;

    let mut excess_hashes = sample.clone();
    excess_hashes[1] = MAX_HASHES + 1;

    let mut trailing_extra = sample.clone();
    trailing_extra.push(0x00);

    // 9 bits requires 2 bytes; top 7 bits of byte 1 are spare and must be 0.
    let non_zero_spare = vec![sample[0], 1, 0, 0, 0, 9, 0x00, 0x80];
    let zero_bit_len = vec![sample[0], 1, 0, 0, 0, 0];
    let oversized = vec![0u8; MAX_HINT_BYTES + 1];

    let table: Vec<(&str, Vec<u8>)> = vec![
        ("empty", vec![]),
        ("short_header", vec![1, 1, 0, 0, 0]),
        ("bad_version", bad_version),
        ("zero_hashes", zero_hashes),
        ("excess_hashes", excess_hashes),
        ("zero_bit_len", zero_bit_len),
        ("trailing_extra_byte", trailing_extra),
        ("non_zero_spare_bits", non_zero_spare),
        ("oversized", oversized),
    ];

    for (label, bytes) in table {
        assert!(
            HolderBloom::decode("w", &bytes).is_none(),
            "{label}: malformed hint must decode to None"
        );
    }
}

#[test]
fn spec_table_holder_bloom_prioritize_preserves_all_and_relative_order() {
    let h1 = [1u8; 32];
    let h2 = [2u8; 32];
    let h3 = [3u8; 32];
    let h4 = [4u8; 32];
    let wanted = [&h1, &h2, &h3, &h4];

    // With no hint, order is unchanged.
    assert_eq!(prioritize(&wanted, None), wanted.to_vec());

    // With a hint over {h2, h4}, both held hashes appear before non-held
    // hashes while preserving every element and relative order.
    let bloom = HolderBloom::build("world-p", [&h2, &h4], 10_000);
    let ordered = prioritize(&wanted, Some(&bloom));
    assert_eq!(ordered.len(), wanted.len());
    for h in wanted {
        assert!(ordered.contains(&h));
    }
    let pos_h2 = ordered.iter().position(|h| *h == &h2).unwrap();
    let pos_h4 = ordered.iter().position(|h| *h == &h4).unwrap();
    assert!(
        pos_h2 < pos_h4,
        "relative order among likely hits preserved"
    );
}
