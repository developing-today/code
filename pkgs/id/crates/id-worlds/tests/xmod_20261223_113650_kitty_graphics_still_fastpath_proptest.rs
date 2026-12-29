//! ABI scope: host-side Rust property test (`kitty_graphics`/`kitty_still`/`kitty_fastpath`);
//! defines no C/WASM FFI exports or Roc platform shims. Guest-to-host ABI contracts
//! live in `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`.
//!
//! Cross-module property-based tests for `kitty_graphics`, `kitty_still`, and
//! `kitty_fastpath` (audit run `20261223-113650`, pick #2 `[2f52f7d20def]`).

use std::num::NonZeroU32;

use id_worlds::kitty_fastpath::{
    FrameRect, PixelFormat, ShmTransfer, encode_compose, encode_frame, encode_placeholder_query,
    encode_virtual_placement, parse_placeholder_reply,
};
use id_worlds::kitty_graphics::{
    Action, GraphicsGate, PayloadClass, Placement, StillPayload, encode_delete, encode_placement,
    encode_query, encode_still,
};
use id_worlds::kitty_still::{CellBudget, FALLBACK_CELL_HEIGHT_PX, FALLBACK_CELL_WIDTH_PX};
use proptest::prelude::*;

fn arb_payload_class() -> impl Strategy<Value = PayloadClass> {
    prop_oneof![
        Just(PayloadClass::Png),
        Just(PayloadClass::Rgba),
        Just(PayloadClass::RgbaZlib),
    ]
}

fn arb_pixel_format() -> impl Strategy<Value = PixelFormat> {
    prop_oneof![
        Just(PixelFormat::Png),
        Just(PixelFormat::Rgba),
        Just(PixelFormat::Rgb),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `PayloadClass` query IDs round-trip bijectively, `GraphicsGate` defaults
    /// closed until an `OK` reply is observed for that query ID, and
    /// `encode_still` / `encode_placement` / `encode_delete` emit well-formed
    /// APC sequences (`\x1b_G...\x1b\\`).
    #[test]
    fn kitty_graphics_gate_and_apc_framing_invariants(
        class in arb_payload_class(),
        raw_id in 1u32..10_000,
        width in 1u32..16,
        height in 1u32..16,
        compress in any::<bool>(),
    ) {
        let qid = class.query_id();
        prop_assert_eq!(PayloadClass::from_query_id(qid), Some(class));
        prop_assert!(encode_query(class).starts_with("\x1b_G"));
        prop_assert!(encode_query(class).ends_with("\x1b\\"));

        // Disabled gate never emits queries and never accepts.
        let mut disabled = GraphicsGate::new(false);
        prop_assert!(disabled.query(class).is_none());
        prop_assert!(!disabled.accepts(class));

        // Enabled gate emits a query; re-querying re-emits and closes the
        // class again until a matching answer is recorded (kitty_graphics
        // `GraphicsGate::query` contract). Accepts only after an OK reply.
        let mut enabled = GraphicsGate::new(true);
        prop_assert!(!enabled.accepts(class));
        prop_assert!(enabled.query(class).is_some());
        prop_assert!(enabled.query(class).is_some());
        prop_assert!(!enabled.accepts(class));
        let ok_reply = format!("Gi={qid};OK");
        prop_assert!(enabled.observe_reply(ok_reply.as_bytes()));
        prop_assert!(enabled.accepts(class));

        let image_id = NonZeroU32::new(raw_id)
            .ok_or_else(|| TestCaseError::fail("NonZeroU32::new failed"))?;
        let byte_len = usize::try_from(width)
            .unwrap_or(1)
            .saturating_mul(usize::try_from(height).unwrap_or(1))
            .saturating_mul(4);
        let rgba = vec![0x7fu8; byte_len];
        let encoded = encode_still(
            image_id,
            StillPayload::Rgba {
                data: &rgba,
                width,
                height,
                compress,
            },
            Action::Store,
        )
        .map_err(|err| TestCaseError::fail(format!("encode_still failed: {err:?}")))?;
        prop_assert!(encoded.starts_with("\x1b_G"));
        prop_assert!(encoded.ends_with("\x1b\\"));

        let placed = encode_placement(
            image_id,
            Placement {
                placement_id: None,
                columns: Some(4),
                rows: Some(2),
                z_index: Some(0),
            },
        );
        prop_assert!(placed.starts_with("\x1b_G") && placed.ends_with("\x1b\\"));
        let deleted = encode_delete(image_id);
        prop_assert!(deleted.starts_with("\x1b_G") && deleted.ends_with("\x1b\\"));
    }

    /// `CellBudget` falls back to `(FALLBACK_CELL_WIDTH_PX, FALLBACK_CELL_HEIGHT_PX)`
    /// when `cell_px` is `None` or contains zero, and `pixel_box()` scales linearly
    /// with `(columns, rows)` without overflow.
    #[test]
    fn kitty_still_cell_budget_dimensions(
        columns in 1u16..200,
        rows in 1u16..100,
        cell_px in prop::option::of((0u16..40, 0u16..40)),
    ) {
        let budget = CellBudget {
            columns,
            rows,
            cell_px,
        };
        let (cw, ch) = budget.cell_size();
        match cell_px {
            Some((w, h)) if w > 0 && h > 0 => {
                prop_assert_eq!(cw, u32::from(w));
                prop_assert_eq!(ch, u32::from(h));
            }
            _ => {
                prop_assert_eq!(cw, u32::from(FALLBACK_CELL_WIDTH_PX));
                prop_assert_eq!(ch, u32::from(FALLBACK_CELL_HEIGHT_PX));
            }
        }
        let (pw, ph) = budget.pixel_box();
        prop_assert_eq!(pw, u32::from(columns).saturating_mul(cw));
        prop_assert_eq!(ph, u32::from(rows).saturating_mul(ch));
    }

    /// `kitty_fastpath` SHM transfer, animation frame bounds, virtual placement,
    /// and placeholder reply parsing invariants.
    #[test]
    fn kitty_fastpath_shm_frame_and_placeholder_invariants(
        raw_id in 1u32..10_000,
        format in arb_pixel_format(),
        root_w in 4u32..64,
        root_h in 4u32..64,
        name_suffix in "[a-z0-9_-]{1,12}",
        cols in 1u32..64,
        rows in 1u32..32,
    ) {
        let image_id = NonZeroU32::new(raw_id)
            .ok_or_else(|| TestCaseError::fail("NonZeroU32 failed"))?;
        let shm_name = format!("/id-shm-{name_suffix}");
        let transfer = ShmTransfer::encode(image_id, format, root_w, root_h, &shm_name)
            .map_err(|err| TestCaseError::fail(format!("ShmTransfer::encode failed: {err:?}")))?;
        prop_assert_eq!(transfer.name, shm_name);
        prop_assert!(transfer.sequence.starts_with("\x1b_G"));
        prop_assert!(transfer.sequence.ends_with("\x1b\\"));

        // Valid in-bounds frame succeeds; out-of-bounds frame fails closed.
        let ok_rect = FrameRect {
            x: 0,
            y: 0,
            width: root_w,
            height: root_h,
        };
        let frame_seq = encode_frame(image_id, format, root_w, root_h, ok_rect, "AAAA")
            .map_err(|err| TestCaseError::fail(format!("encode_frame failed: {err:?}")))?;
        prop_assert!(frame_seq.starts_with("\x1b_G") && frame_seq.ends_with("\x1b\\"));

        let oob_rect = FrameRect {
            x: root_w,
            y: 0,
            width: 1,
            height: 1,
        };
        prop_assert!(encode_frame(image_id, format, root_w, root_h, oob_rect, "AAAA").is_err());

        let compose = encode_compose(image_id, 2, 0, 0);
        prop_assert!(compose.starts_with("\x1b_G") && compose.ends_with("\x1b\\"));

        let q = encode_placeholder_query(image_id);
        prop_assert!(q.starts_with("\x1b_G") && q.ends_with("\x1b\\"));
        let reply = format!("\x1b_Gi={raw_id},e=T,U=1,C=1;OK\x1b\\");
        let parsed = parse_placeholder_reply(reply.as_bytes(), image_id)
            .ok_or_else(|| TestCaseError::fail("parse_placeholder_reply returned None"))?;
        prop_assert!(parsed.unicode_placeholders);

        let nz_cols = NonZeroU32::new(cols)
            .ok_or_else(|| TestCaseError::fail("cols NonZeroU32 failed"))?;
        let nz_rows = NonZeroU32::new(rows)
            .ok_or_else(|| TestCaseError::fail("rows NonZeroU32 failed"))?;
        let vp = encode_virtual_placement(image_id, nz_cols, nz_rows);
        prop_assert!(vp.starts_with("\x1b_G") && vp.ends_with("\x1b\\"));
    }
}
