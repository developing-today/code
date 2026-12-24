#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::num::NonZeroU32;

use id_worlds::kitty_graphics::{
    Action, GraphicsGate, KittyGraphicsError, PayloadClass, Placement, PngInfo, StillPayload,
    encode_delete, encode_placement, encode_query, encode_still,
};

// Minimal valid 1x1 transparent PNG.
const ONE_BY_ONE_PNG: &[u8] = &[
    0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, b'I', b'H', b'D', b'R',
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0a, b'I', b'D', b'A', b'T', 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xae,
    0x42, 0x60, 0x82,
];

#[test]
fn parses_png_and_encodes_still_placement_and_delete() {
    let info = PngInfo::parse(ONE_BY_ONE_PNG).unwrap();
    assert_eq!(info.width, 1);
    assert_eq!(info.height, 1);
    assert!(info.fits_within(10, 10));
    assert!(matches!(
        PngInfo::parse(b""),
        Err(KittyGraphicsError::EmptyPayload)
    ));
    assert!(matches!(
        PngInfo::parse(b"not-png"),
        Err(KittyGraphicsError::NotPng)
    ));

    let id = NonZeroU32::new(7).unwrap();
    let encoded = encode_still(id, StillPayload::Png(ONE_BY_ONE_PNG), Action::Store).unwrap();
    assert!(encoded.starts_with("\x1b_G"));
    assert!(encoded.ends_with("\x1b\\"));

    let placed = encode_placement(
        id,
        Placement {
            placement_id: NonZeroU32::new(1),
            columns: Some(4),
            rows: Some(2),
            z_index: Some(0),
        },
    );
    assert!(placed.contains("i=7"));
    let deleted = encode_delete(id);
    assert!(deleted.contains("a=d"));
}

#[test]
fn graphics_gate_tracks_query_and_acceptance() {
    for class in PayloadClass::ALL {
        assert_eq!(PayloadClass::from_query_id(class.query_id()), Some(class));
        assert!(encode_query(class).starts_with("\x1b_G"));
    }

    let mut gate = GraphicsGate::new(true);
    assert!(!gate.accepts(PayloadClass::Png));
    assert!(gate.query(PayloadClass::Png).is_some());
    // Re-querying closes the class until a matching answer is recorded.
    assert!(gate.query(PayloadClass::Png).is_some());
    assert!(!gate.accepts(PayloadClass::Png));

    gate.record_answer(PayloadClass::Png, true);
    assert!(gate.accepts(PayloadClass::Png));

    let id = NonZeroU32::new(3).unwrap();
    let out = gate
        .encode_still(id, StillPayload::Png(ONE_BY_ONE_PNG), Action::Store)
        .unwrap();
    assert!(out.is_some());
}
