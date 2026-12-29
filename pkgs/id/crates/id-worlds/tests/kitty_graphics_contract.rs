#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::num::NonZeroU32;

use id_worlds::kitty_graphics::{
    Action, GraphicsGate, PayloadClass, Placement, PngInfo, StillPayload, encode_delete,
    encode_placement, encode_query, encode_still,
};

// 1x1 transparent PNG
const ONE_BY_ONE_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

#[test]
fn png_parse_encode_and_graphics_gate_lifecycle() {
    let info = PngInfo::parse(ONE_BY_ONE_PNG).unwrap();
    assert_eq!((info.width, info.height), (1, 1));
    assert!(info.fits_within(10, 10));

    let id = NonZeroU32::new(7).unwrap();
    let seq = encode_still(id, StillPayload::Png(ONE_BY_ONE_PNG), Action::Store).unwrap();
    assert!(seq.starts_with("\x1b_G"));
    assert!(seq.ends_with("\x1b\\"));

    let place = encode_placement(id, Placement::default());
    assert!(place.contains("i=7"));
    assert!(encode_delete(id).contains("a=d"));

    let mut gate = GraphicsGate::new(true);
    assert!(!gate.accepts(PayloadClass::Png));
    assert_eq!(
        gate.query(PayloadClass::Png).as_deref(),
        Some(encode_query(PayloadClass::Png))
    );
    assert!(gate.observe_reply(b"Gi=41;OK"));
    assert!(gate.accepts(PayloadClass::Png));
    assert!(
        gate.encode_still(id, StillPayload::Png(ONE_BY_ONE_PNG), Action::Store)
            .unwrap()
            .is_some()
    );
}
