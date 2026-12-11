#![allow(clippy::unwrap_used, clippy::expect_used)]

use atlas_core::shingles::{
    DEFAULT_NEAR_EXACT_THRESHOLD, NORMALIZER_VERSION, SHINGLE_WIDTH, STANDARD_JACCARD_WEIGHT,
    STANDARD_RRF_WEIGHT, ShingleSet, TIE_WINDOW, jaccard, normalize_tokens, xxhash64,
};

#[test]
fn shingles_normalization_hashing_and_jaccard() {
    assert_eq!(NORMALIZER_VERSION, 1);
    assert_eq!(SHINGLE_WIDTH, 5);
    assert!((STANDARD_RRF_WEIGHT + STANDARD_JACCARD_WEIGHT - 1.0).abs() < 1e-9);
    assert!(DEFAULT_NEAR_EXACT_THRESHOLD > 0.0);
    assert!(TIE_WINDOW > 0.0);

    let toks = normalize_tokens("Hello, World! Atlas-Search 2026.");
    assert!(toks.len() >= 4);

    assert_eq!(xxhash64(b"atlas"), xxhash64(b"atlas"));
    assert_ne!(xxhash64(b"atlas"), xxhash64(b"fleet"));

    let s1 = ShingleSet::from_text("one two three four five six seven");
    let s2 = ShingleSet::from_tokens(&normalize_tokens("one two three four five six seven"));
    assert_eq!(s1.version, NORMALIZER_VERSION);
    assert_eq!(s1.hashes, s2.hashes);
    assert!((jaccard(&s1.hashes, &s2.hashes) - 1.0).abs() < 1e-9);

    let s3 = ShingleSet::from_text("alpha beta gamma delta epsilon zeta eta");
    assert!((jaccard(&s1.hashes, &s3.hashes) - 0.0).abs() < 1e-9);
}
