#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_cert::chain::{TrustSelection, hex_bytes, parse_cert};

#[test]
fn trust_selection_round_trip_and_hex_bytes() {
    for sel in [
        TrustSelection::All,
        TrustSelection::Classical,
        TrustSelection::Pq,
    ] {
        assert_eq!(TrustSelection::parse(sel.as_str()).unwrap(), sel);
    }
    assert!(TrustSelection::parse("unknown-trust").is_err());

    assert_eq!(hex_bytes(&[0x00, 0x0a, 0xff]), "000aff");
    assert_eq!(hex_bytes(&[]), "");
    assert!(parse_cert(b"not-a-der-cert").is_err());
}
