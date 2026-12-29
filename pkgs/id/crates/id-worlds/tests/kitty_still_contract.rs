#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::kitty_graphics::{GraphicsGate, PayloadClass};
use id_worlds::kitty_still::{
    CellBudget, FALLBACK_CELL_HEIGHT_PX, FALLBACK_CELL_WIDTH_PX, StillPrepError, prepare_still,
};

const ONE_BY_ONE_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

#[test]
fn prepare_still_respects_budget_and_gate() {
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
    assert_eq!(
        budget.pixel_box(),
        (
            10 * u32::from(FALLBACK_CELL_WIDTH_PX),
            5 * u32::from(FALLBACK_CELL_HEIGHT_PX)
        )
    );

    let mut gate = GraphicsGate::new(true);
    assert!(prepare_still(&[], budget, &gate).unwrap().is_none());
    assert!(
        prepare_still(ONE_BY_ONE_PNG, budget, &gate)
            .unwrap()
            .is_none()
    );

    gate.record_answer(PayloadClass::Png, true);
    assert!(matches!(
        prepare_still(&[], budget, &gate),
        Err(StillPrepError::EmptyAsset)
    ));
    let prepared = prepare_still(ONE_BY_ONE_PNG, budget, &gate)
        .unwrap()
        .unwrap();
    assert!(prepared.is_passthrough());
    assert_eq!((prepared.width(), prepared.height()), (1, 1));
}
