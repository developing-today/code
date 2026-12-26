//! Cross-module property-based tests for `kitty_graphics`, `kitty_still`, and `kitty_fastpath`.
//!
//! Additive audit coverage for `developing-today/code` (`pkgs/id/crates/id-worlds`, Refs #20785).

#![allow(missing_docs)]

use std::num::NonZeroU32;

use id_worlds::kitty_fastpath::{
    FastpathError, FrameRect, PixelFormat, ShmStep, ShmTransfer, encode_compose, encode_frame,
    encode_placeholder_query, encode_virtual_placement, parse_placeholder_reply,
};
use id_worlds::kitty_graphics::{
    Action, GraphicsGate, KittyGraphicsError, PayloadClass, Placement, StillPayload, encode_delete,
    encode_placement, encode_query, encode_still,
};
use id_worlds::kitty_still::{
    CellBudget, FALLBACK_CELL_HEIGHT_PX, FALLBACK_CELL_WIDTH_PX, StillPrepError, prepare_still,
};
use proptest::prelude::*;

fn arb_pixel_format() -> impl Strategy<Value = PixelFormat> {
    prop_oneof![
        Just(PixelFormat::Png),
        Just(PixelFormat::Rgba),
        Just(PixelFormat::Rgb),
    ]
}

proptest! {
    #[test]
    fn graphics_gate_query_id_bijection_and_fail_closed(
        id_raw in 1_u32..=10_000_u32,
        class_idx in 0_usize..=2_usize,
        cols in prop::option::of(1_u16..=200_u16),
        rows in prop::option::of(1_u16..=80_u16),
        z_index in prop::option::of(-100_i32..=100_i32),
    ) {
        for class in PayloadClass::ALL {
            let qid = class.query_id();
            prop_assert_eq!(PayloadClass::from_query_id(qid), Some(class));
            let query = encode_query(class);
            prop_assert!(query.starts_with("\x1b_G"));
            prop_assert!(query.ends_with("\x1b\\"));
        }
        prop_assert_eq!(PayloadClass::from_query_id(31), None);

        let class = PayloadClass::ALL[class_idx];
        let mut disabled = GraphicsGate::new(false);
        prop_assert_eq!(disabled.query(class), None);
        prop_assert!(!disabled.accepts(class));

        let mut gate = GraphicsGate::new(true);
        let first_q = gate.query(class);
        prop_assert!(first_q.is_some());
        // Re-querying is not one-shot on current main: `GraphicsGate::query`
        // re-sends the class query and closes that class until a matching
        // answer is recorded (see `test_requery_pauses_only_the_selected_payload_class`
        // in `kitty_graphics`); it returns the query again, not `None`.
        prop_assert_eq!(gate.query(class), first_q);
        prop_assert!(!gate.accepts(class));

        let Some(image_id) = NonZeroU32::new(id_raw) else {
            return Err(TestCaseError::fail("non-zero u32 expected"));
        };
        let rgba = [0_u8; 4];
        let payload = StillPayload::Rgba {
            data: &rgba,
            width: 1,
            height: 1,
            compress: class == PayloadClass::RgbaZlib,
        };
        if class != PayloadClass::Png {
            let gated_closed = gate.encode_still(image_id, payload, Action::Store);
            prop_assert_eq!(gated_closed.ok(), Some(None));
        }

        let reply = format!("Gi={};OK", class.query_id());
        prop_assert!(gate.observe_reply(reply.as_bytes()));
        prop_assert!(gate.accepts(class));

        if class != PayloadClass::Png {
            let gated_open = gate.encode_still(image_id, payload, Action::Store);
            prop_assert!(matches!(gated_open, Ok(Some(_))));
        }

        let placement = Placement {
            placement_id: NonZeroU32::new(1),
            columns: cols,
            rows,
            z_index,
        };
        let placed = encode_placement(image_id, placement);
        prop_assert!(placed.starts_with("\x1b_Ga=p,"));
        prop_assert!(placed.ends_with(",q=2\x1b\\"));

        let deleted = encode_delete(image_id);
        prop_assert_eq!(deleted, format!("\x1b_Ga=d,d=I,i={image_id},q=2\x1b\\"));
    }

    #[test]
    fn encode_still_rgba_validates_geometry_and_size(
        id_raw in 1_u32..=50_000_u32,
        width in 1_u32..=16_u32,
        height in 1_u32..=16_u32,
        compress in any::<bool>(),
        fill in any::<u8>(),
    ) {
        let Some(image_id) = NonZeroU32::new(id_raw) else {
            return Err(TestCaseError::fail("non-zero u32 expected"));
        };
        let expected_len = (width as usize) * (height as usize) * 4;
        let data = vec![fill; expected_len];
        let payload = StillPayload::Rgba {
            data: &data,
            width,
            height,
            compress,
        };
        let encoded = encode_still(image_id, payload, Action::Store);
        let Ok(seq) = encoded else {
            return Err(TestCaseError::fail("valid RGBA still must encode"));
        };
        prop_assert!(seq.starts_with("\x1b_Ga=t,f=32,t=d,"));
        prop_assert!(seq.ends_with("\x1b\\"));
        prop_assert_eq!(seq.contains(",o=z"), compress);

        let bad_payload = StillPayload::Rgba {
            data: &data[..expected_len - 1],
            width,
            height,
            compress,
        };
        let err = encode_still(image_id, bad_payload, Action::Store);
        prop_assert!(matches!(err, Err(KittyGraphicsError::SizeMismatch { .. })), "assertion failed");
    }

    #[test]
    fn cell_budget_and_prepare_still_fail_closed_and_error_guards(
        cols in 1_u16..=120_u16,
        rows in 1_u16..=60_u16,
        cell_px in prop::option::of((1_u16..=32_u16, 1_u16..=48_u16)),
        garbage in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let budget = CellBudget {
            columns: cols,
            rows,
            cell_px,
        };
        let (cw, ch) = budget.cell_size();
        match cell_px {
            Some((w, h)) => {
                prop_assert_eq!(cw, u32::from(w));
                prop_assert_eq!(ch, u32::from(h));
            }
            None => {
                prop_assert_eq!(cw, u32::from(FALLBACK_CELL_WIDTH_PX));
                prop_assert_eq!(ch, u32::from(FALLBACK_CELL_HEIGHT_PX));
            }
        }
        let (bw, bh) = budget.pixel_box();
        prop_assert_eq!(bw, u32::from(cols) * cw);
        prop_assert_eq!(bh, u32::from(rows) * ch);

        let closed_gate = GraphicsGate::new(false);
        prop_assert!(matches!(
            prepare_still(&garbage, budget, &closed_gate),
            Ok(None)
        ));

        let mut open_gate = GraphicsGate::new(true);
        open_gate.record_answer(PayloadClass::Png, true);
        let empty_budget = CellBudget {
            columns: 0,
            rows,
            cell_px,
        };
        prop_assert_eq!(
            prepare_still(&garbage, empty_budget, &open_gate).err(),
            Some(StillPrepError::EmptyBudget)
        );
        prop_assert_eq!(
            prepare_still(&[], budget, &open_gate).err(),
            Some(StillPrepError::EmptyAsset)
        );
        if !garbage.starts_with(b"\x89PNG\r\n\x1a\n") {
            prop_assert_eq!(
                prepare_still(&garbage, budget, &open_gate).err(),
                Some(StillPrepError::NotPng)
            );
        }
    }

    #[test]
    fn fastpath_shm_frame_and_placeholder_invariants(
        id_raw in 1_u32..=10_000_u32,
        fmt in arb_pixel_format(),
        shm_body in "[a-zA-Z0-9._-]{1,32}",
        leading_slash in any::<bool>(),
        root_w in 2_u32..=512_u32,
        root_h in 2_u32..=512_u32,
        frame_num in 1_u32..=16_u32,
        cols in 1_u32..=120_u32,
        rows in 1_u32..=60_u32,
    ) {
        prop_assert_eq!(
            ShmTransfer::STEPS,
            [
                ShmStep::WriteObject,
                ShmStep::SendSequence,
                ShmStep::TerminalReadsAndUnlinks,
                ShmStep::RetireName,
            ]
        );
        let Some(image_id) = NonZeroU32::new(id_raw) else {
            return Err(TestCaseError::fail("non-zero u32 expected"));
        };
        let shm_name = if leading_slash {
            format!("/{shm_body}")
        } else {
            shm_body.clone()
        };
        let encoded_shm = ShmTransfer::encode(image_id, fmt, root_w, root_h, &shm_name);
        let Ok(transfer) = encoded_shm else {
            return Err(TestCaseError::fail("valid POSIX shm name must encode"));
        };
        prop_assert_eq!(transfer.name, shm_name);
        prop_assert!(transfer.sequence.starts_with("\x1b_Ga=t,"));
        prop_assert!(transfer.sequence.contains(",t=s,"));
        prop_assert!(transfer.sequence.ends_with("\x1b\\"));

        // Nested slash and empty names are rejected.
        let nested = format!("/{shm_body}/sub");
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, fmt, root_w, root_h, &nested),
            Err(FastpathError::InvalidShmName(_))
        ));
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, fmt, root_w, root_h, ""),
            Err(FastpathError::InvalidShmName(_))
        ));

        let valid_rect = FrameRect {
            x: 1,
            y: 1,
            width: root_w - 1,
            height: root_h - 1,
        };
        let frame_seq = encode_frame(image_id, fmt, root_w, root_h, valid_rect, "AAAA");
        prop_assert!(frame_seq.is_ok());

        let oob_rect = FrameRect {
            x: 1,
            y: 0,
            width: root_w,
            height: root_h,
        };
        prop_assert!(matches!(
            encode_frame(image_id, fmt, root_w, root_h, oob_rect, "AAAA"),
            Err(FastpathError::InvalidRect(_))
        ));

        let compose = encode_compose(image_id, frame_num, 0, 0);
        prop_assert_eq!(
            compose,
            format!("\x1b_Ga=c,i={image_id},r={frame_num},x=0,y=0\x1b\\")
        );

        let pq = encode_placeholder_query(image_id);
        prop_assert!(pq.starts_with("\x1b_G"));
        prop_assert!(pq.ends_with("\x1b\\"));

        // A placeholder feature reply must carry the `e=T` query marker the
        // query itself sent (`encode_placeholder_query`); without it
        // `parse_placeholder_reply` returns `None` on current main.
        let reply = format!("\x1b_Gi={image_id},e=T,U=1,C=1;OK\x1b\\");
        let parsed = parse_placeholder_reply(reply.as_bytes(), image_id);
        prop_assert!(parsed.is_some());
        if let Some(support) = parsed {
            prop_assert!(support.unicode_placeholders);
            prop_assert!(support.unchanged_cursor);
        }

        if let (Some(c), Some(r)) = (NonZeroU32::new(cols), NonZeroU32::new(rows)) {
            let vp = encode_virtual_placement(image_id, c, r);
            prop_assert_eq!(
                vp,
                format!("\x1b_Ga=p,U=1,i={image_id},c={c},r={r},q=2\x1b\\")
            );
        }
    }
}
