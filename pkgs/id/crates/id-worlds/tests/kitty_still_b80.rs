#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::borrow::Cow;
use std::collections::HashMap;

use id_worlds::kitty_graphics::{GraphicsGate, PayloadClass};
use id_worlds::kitty_still::{
    CellBudget, FALLBACK_CELL_HEIGHT_PX, FALLBACK_CELL_WIDTH_PX, StillLookupError, StillPrepError,
    StillSource, lookup_still, prepare_still,
};

const ONE_BY_ONE_PNG: &[u8] = &[
    0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, b'I', b'H', b'D', b'R',
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0a, b'I', b'D', b'A', b'T', 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xae,
    0x42, 0x60, 0x82,
];

struct MemStillSource(HashMap<blake3::Hash, Vec<u8>>);

impl StillSource for MemStillSource {
    fn still_asset(&self, content: &blake3::Hash) -> Option<Cow<'_, [u8]>> {
        self.0.get(content).map(|v| Cow::Borrowed(v.as_slice()))
    }
}

#[test]
fn prepares_passthrough_png_and_enforces_budget_and_errors() {
    let budget = CellBudget {
        columns: 10,
        rows: 5,
        cell_px: None,
    };
    assert_eq!(
        budget.cell_size(),
        (
            u32::from(FALLBACK_CELL_WIDTH_PX),
            u32::from(FALLBACK_CELL_HEIGHT_PX)
        )
    );
    assert_eq!(budget.pixel_box(), (100, 100));

    let mut gate = GraphicsGate::new(true);
    gate.record_answer(PayloadClass::Png, true);
    let prepared = prepare_still(ONE_BY_ONE_PNG, budget, &gate)
        .unwrap()
        .unwrap();
    assert_eq!(prepared.width(), 1);
    assert_eq!(prepared.height(), 1);
    assert!(prepared.is_passthrough());

    let empty_budget = CellBudget {
        columns: 0,
        rows: 5,
        cell_px: None,
    };
    assert!(matches!(
        prepare_still(ONE_BY_ONE_PNG, empty_budget, &gate),
        Err(StillPrepError::EmptyBudget)
    ));
}

#[test]
fn lookup_still_verifies_content_hash() {
    let good_hash = blake3::hash(ONE_BY_ONE_PNG);
    let wrong_hash = blake3::hash(b"different");
    let mut map = HashMap::new();
    map.insert(good_hash, ONE_BY_ONE_PNG.to_vec());
    map.insert(wrong_hash, ONE_BY_ONE_PNG.to_vec());
    let src = MemStillSource(map);

    assert_eq!(
        lookup_still(&src, &good_hash).unwrap().as_ref(),
        ONE_BY_ONE_PNG
    );
    assert!(matches!(
        lookup_still(&src, &wrong_hash),
        Err(StillLookupError::HashMismatch { .. })
    ));
    assert!(matches!(
        lookup_still(&src, &blake3::hash(b"missing")),
        Err(StillLookupError::Missing(_))
    ));
}
