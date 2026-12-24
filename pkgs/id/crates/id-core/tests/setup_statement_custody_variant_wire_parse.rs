#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::setup_statement::{CustodyVariant, SetupError};

#[test]
fn custody_variant_wire_form_round_trips_and_rejects_unknown() {
    let cases = [
        (CustodyVariant::A, "a"),
        (CustodyVariant::B, "b"),
        (CustodyVariant::C, "c"),
        (CustodyVariant::DReady, "d-ready"),
    ];
    for (variant, wire) in cases {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(CustodyVariant::parse(wire), Ok(variant));
    }
    for bad in ["", "A", "d", "d_ready", "e"] {
        assert_eq!(
            CustodyVariant::parse(bad),
            Err(SetupError::UnknownCustodyVariant(bad.to_owned()))
        );
    }
}
