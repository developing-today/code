#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::recovery_codes::RecoverySeed;

#[test]
fn seed_clears_top_four_bits_and_roundtrips_through_code() {
    let raw = [0xffu8; 13];
    let seed = RecoverySeed::from_entropy(raw);
    assert_eq!(seed.as_bytes()[0], 0x0f);
    assert!(seed.as_bytes()[1..].iter().all(|&b| b == 0xff));

    let code = seed.to_code();
    assert_eq!(code.canonical(), "ZZZZZZZZZZZZZZZZZZZZ");
    let recovered = RecoverySeed::from_code(&code);
    assert_eq!(recovered.as_bytes(), seed.as_bytes());

    let dbg = format!("{seed:?}");
    assert_eq!(dbg, "RecoverySeed(<redacted>)");
}
