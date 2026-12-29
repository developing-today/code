#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::hex::hex_encode;
use id_core::recovery_codes::{RecoveryCode, RecoverySeed, RecoverySlot};

#[test]
fn published_5888_vector_matches_every_derived_artifact() {
    let identity: [u8; 32] = std::array::from_fn(|i| u8::try_from(i).unwrap());
    let seed = RecoverySeed::from_entropy(std::array::from_fn(|i| u8::try_from(i).unwrap()));
    let slot = RecoverySlot::new(0).unwrap();

    assert_eq!(
        seed.to_code().printed().as_str(),
        "0082-0C20-A1G7-104G-M2RC"
    );
    assert_eq!(
        hex_encode(&seed.signing_key(&identity, slot).to_bytes()),
        "ff8bb0c3394081cb029d87da441dd3f444ea6e508e6d6c8d1d175a11e210f99a"
    );
    assert_eq!(
        hex_encode(seed.public_key(&identity, slot).as_bytes()),
        "bf84a3db9047871d529efc602dfef543cf0a620fd3bc0fe944f5fe447b2f513f"
    );
    let commitment = seed.commitment(&identity, slot);
    assert_eq!(
        hex_encode(&commitment.0),
        "1177777cf67e33ed69e0746c5569f0a8638d3e4ac661bffc225889c7f8407163"
    );

    let typed = RecoveryCode::parse("0082-0c20-a1g7-104g-m2rc").unwrap();
    assert!(typed.matches(&identity, slot, &commitment));
}
