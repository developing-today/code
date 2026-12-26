#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based and invariant tests for `kitty_fastpath`, `kitty_graphics`,
//! and `kitty_still`.
//!
//! Audited modules:
//! - `pkgs/id/crates/id-worlds/src/kitty_fastpath.rs`
//! - `pkgs/id/crates/id-worlds/src/kitty_graphics.rs`
//! - `pkgs/id/crates/id-worlds/src/kitty_still.rs`

use std::num::NonZeroU32;

use id_worlds::kitty_fastpath::{
    FastpathError, FrameRect, KeyEventKind, POP_KEYBOARD_FLAGS, PixelFormat, SYNC_BEGIN, SYNC_END,
    SYNC_QUERY, ShmTransfer, SyncSupport, encode_compose, encode_frame, encode_placeholder_query,
    encode_virtual_placement, parse_key_event, parse_placeholder_reply, parse_sync_reply,
    push_keyboard_flags,
};
use id_worlds::kitty_graphics::{
    Action, GraphicsGate, KittyGraphicsError, PayloadClass, Placement, PngInfo, StillPayload,
    encode_delete, encode_placement, encode_query, encode_still,
};
use id_worlds::kitty_still::{
    CellBudget, FALLBACK_CELL_HEIGHT_PX, FALLBACK_CELL_WIDTH_PX, StillPrepError, prepare_still,
};
use proptest::prelude::*;

fn nz(n: u32) -> NonZeroU32 {
    match NonZeroU32::new(n.max(1)) {
        Some(v) => v,
        None => unreachable!(),
    }
}

proptest! {
    #[test]
    fn shm_transfer_accepts_valid_posix_names_and_rejects_bad_names(
        id in 1u32..10_000u32,
        w in 1u32..1024u32,
        h in 1u32..1024u32,
        leading_slash in any::<bool>(),
        body in "[A-Za-z0-9._-]{1,32}",
    ) {
        let name = if leading_slash {
            format!("/{body}")
        } else {
            body.clone()
        };
        let encoded = ShmTransfer::encode(nz(id), PixelFormat::Rgba, w, h, &name);
        prop_assert!(encoded.is_ok());
        if let Ok(tx) = encoded {
            prop_assert!(tx.sequence.starts_with("\x1b_Ga=t,f=32,t=s,"));
            prop_assert!(tx.sequence.ends_with("\x1b\\"));
        }

        // Embedded slash after leading position must be rejected.
        let nested = format!("/{body}/sub");
        prop_assert!(matches!(
            ShmTransfer::encode(nz(id), PixelFormat::Rgba, w, h, &nested),
            Err(FastpathError::InvalidShmName(_))
        ));
    }

    #[test]
    fn parse_key_event_roundtrips_encoded_kitty_csi_u(
        key_code in 32u32..127u32,
        modifiers in 0u8..128u8,
        event_idx in 0u8..3u8,
    ) {
        let (event_num, expected_kind) = match event_idx {
            0 => (1, KeyEventKind::Press),
            1 => (2, KeyEventKind::Repeat),
            _ => (3, KeyEventKind::Release),
        };
        let encoded_mod = u16::from(modifiers) + 1;
        let seq = format!("\x1b[{key_code};{encoded_mod}:{event_num}u");
        let parsed = parse_key_event(seq.as_bytes());
        prop_assert!(parsed.is_some());
        if let Some(ev) = parsed {
            prop_assert_eq!(ev.key_code, key_code);
            prop_assert_eq!(ev.modifiers, modifiers);
            prop_assert_eq!(ev.kind, expected_kind);
        }
    }

    #[test]
    fn push_keyboard_flags_formats_exact_csi_sequence(flags in any::<u8>()) {
        prop_assert_eq!(push_keyboard_flags(flags), format!("\x1b[>{flags}u"));
    }

    #[test]
    fn cell_budget_uses_fallback_when_zero_and_multiplies_exact(
        cols in 0u16..500u16,
        rows in 0u16..500u16,
        cw in 0u16..64u16,
        ch in 0u16..64u16,
    ) {
        let budget = CellBudget {
            columns: cols,
            rows,
            cell_px: Some((cw, ch)),
        };
        let (eff_w, eff_h) = budget.cell_size();
        if cw > 0 && ch > 0 {
            prop_assert_eq!((eff_w, eff_h), (u32::from(cw), u32::from(ch)));
        } else {
            prop_assert_eq!(
                (eff_w, eff_h),
                (u32::from(FALLBACK_CELL_WIDTH_PX), u32::from(FALLBACK_CELL_HEIGHT_PX))
            );
        }
        prop_assert_eq!(
            budget.pixel_box(),
            (u32::from(cols) * eff_w, u32::from(rows) * eff_h)
        );
    }

    #[test]
    fn encode_still_rgba_rejects_mismatched_byte_length(
        w in 1u32..16u32,
        h in 1u32..16u32,
        compress in any::<bool>(),
    ) {
        let expected = usize::try_from(w * h * 4).unwrap_or(0);
        let good = vec![0x7fu8; expected];
        let ok = encode_still(
            nz(7),
            StillPayload::Rgba {
                data: &good,
                width: w,
                height: h,
                compress,
            },
            Action::Store,
        );
        prop_assert!(ok.is_ok());

        let short = vec![0x7fu8; expected.saturating_sub(1)];
        let bad = encode_still(
            nz(7),
            StillPayload::Rgba {
                data: &short,
                width: w,
                height: h,
                compress,
            },
            Action::Store,
        );
        prop_assert!(matches!(bad, Err(KittyGraphicsError::SizeMismatch { .. })), "expected Err");
    }
}

#[test]
fn payload_class_query_id_bijection_and_graphics_gate_state_machine() {
    for class in PayloadClass::ALL {
        let qid = class.query_id();
        assert_eq!(PayloadClass::from_query_id(qid), Some(class));
        let q = encode_query(class);
        assert!(q.starts_with("\x1b_Ga=q,"));
        assert!(q.ends_with("\x1b\\"));
    }
    assert_eq!(PayloadClass::from_query_id(31), None);

    // Disabled gate never emits queries and never accepts.
    let mut disabled = GraphicsGate::new(false);
    assert!(disabled.query(PayloadClass::Png).is_none());
    assert!(!disabled.accepts(PayloadClass::Png));

    // Enabled gate tracks outstanding queries and updates acceptance from replies.
    let mut gate = GraphicsGate::new(true);
    assert!(gate.query(PayloadClass::Png).is_some());
    assert!(!gate.accepts(PayloadClass::Png));
    assert!(gate.observe_reply(b"Gi=41;OK"));
    assert!(gate.accepts(PayloadClass::Png));

    assert!(gate.query(PayloadClass::Rgba).is_some());
    assert!(gate.observe_reply(b"Gi=42;ENOTSUP:unsupported"));
    assert!(!gate.accepts(PayloadClass::Rgba));

    // Unsolicited or unknown query ID is ignored.
    assert!(!gate.observe_reply(b"Gi=999;OK"));
}

#[test]
fn fastpath_sync_placeholder_and_frame_rect_invariants() {
    assert_eq!(SYNC_BEGIN, "\x1b[?2026h");
    assert_eq!(SYNC_END, "\x1b[?2026l");
    assert_eq!(SYNC_QUERY, "\x1b[?2026$p");
    assert_eq!(POP_KEYBOARD_FLAGS, "\x1b[<u");

    assert_eq!(
        parse_sync_reply(b"\x1b[?2026;0$y"),
        Some(SyncSupport::NotRecognised)
    );
    assert_eq!(parse_sync_reply(b"\x1b[?2026;1$y"), Some(SyncSupport::Set));
    assert_eq!(
        parse_sync_reply(b"\x1b[?2026;2$y"),
        Some(SyncSupport::Reset)
    );
    assert_eq!(
        parse_sync_reply(b"\x1b[?2026;3$y"),
        Some(SyncSupport::PermanentlySet)
    );
    assert_eq!(
        parse_sync_reply(b"\x1b[?2026;4$y"),
        Some(SyncSupport::PermanentlyReset)
    );
    assert_eq!(parse_sync_reply(b"\x1b[?2026;9$y"), None);
    assert_eq!(parse_sync_reply(b"\x1b[?1000;1$y"), None);

    let q = encode_placeholder_query(nz(55));
    assert!(q.contains("i=55"));
    assert!(parse_placeholder_reply(b"\x1b_Gi=55,e=T;OK\x1b\\", nz(55)).is_some());
    assert!(parse_placeholder_reply(b"\x1b_Gi=56;OK\x1b\\", nz(55)).is_none());

    let vp = encode_virtual_placement(nz(10), nz(4), nz(3));
    assert_eq!(vp, "\x1b_Ga=p,U=1,i=10,c=4,r=3,q=2\x1b\\");

    let compose = encode_compose(nz(10), 2, 4, 8);
    assert!(compose.starts_with("\x1b_Ga=c,"));

    let bad_rect = FrameRect {
        x: 90,
        y: 0,
        width: 20,
        height: 10,
    };
    assert!(matches!(
        encode_frame(nz(10), PixelFormat::Rgba, 100, 100, bad_rect, ""),
        Err(FastpathError::InvalidRect(_))
    ));

    let pl = encode_placement(
        nz(10),
        Placement {
            columns: Some(8),
            rows: Some(4),
            ..Placement::default()
        },
    );
    assert!(pl.contains(",c=8,r=4"));
    let del = encode_delete(nz(10));
    assert!(del.contains("i=10"));
}

#[test]
fn png_info_and_prepare_still_reject_empty_and_non_png() {
    assert_eq!(PngInfo::parse(&[]), Err(KittyGraphicsError::EmptyPayload));
    assert_eq!(
        PngInfo::parse(b"not a png"),
        Err(KittyGraphicsError::NotPng)
    );

    let mut gate = GraphicsGate::new(true);
    // Gate with no accepted classes returns Ok(None).
    let budget = CellBudget {
        columns: 10,
        rows: 5,
        cell_px: None,
    };
    assert_eq!(prepare_still(b"anything", budget, &gate), Ok(None));

    // Once PNG is accepted, empty budget or invalid PNG returns structured errors.
    gate.record_answer(PayloadClass::Png, true);
    let zero_budget = CellBudget {
        columns: 0,
        rows: 5,
        cell_px: None,
    };
    assert_eq!(
        prepare_still(b"anything", zero_budget, &gate),
        Err(StillPrepError::EmptyBudget)
    );
    assert_eq!(
        prepare_still(&[], budget, &gate),
        Err(StillPrepError::EmptyAsset)
    );
    assert_eq!(
        prepare_still(b"not a png", budget, &gate),
        Err(StillPrepError::NotPng)
    );
}
