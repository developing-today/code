//! Property-based and boundary audit tests for `id_worlds::kitty_fastpath`.
//!
//! Refs #20785.

use std::num::NonZeroU32;

use base64::Engine as _;
use id_worlds::kitty_fastpath::{
    FastpathError, FrameRect, KeyEvent, KeyEventKind, POP_KEYBOARD_FLAGS, PixelFormat,
    PlaceholderSupport, SYNC_BEGIN, SYNC_END, SYNC_QUERY, ShmStep, ShmTransfer, SyncSupport,
    encode_compose, encode_frame, encode_frame_update, encode_placeholder_query,
    encode_virtual_placement, parse_key_event, parse_placeholder_reply, parse_sync_reply,
    push_keyboard_flags,
};
use proptest::prelude::*;

const fn pixel_format_at(idx: u8) -> (PixelFormat, u8) {
    match idx % 3 {
        0 => (PixelFormat::Png, 100),
        1 => (PixelFormat::Rgba, 32),
        _ => (PixelFormat::Rgb, 24),
    }
}

const fn key_event_kind_at(idx: u8) -> (KeyEventKind, u8) {
    match idx % 3 {
        0 => (KeyEventKind::Press, 1),
        1 => (KeyEventKind::Repeat, 2),
        _ => (KeyEventKind::Release, 3),
    }
}

proptest! {
    #[test]
    fn prop_shm_transfer_name_validation_and_base64_payload_roundtrip(
        leading_slash in any::<bool>(),
        body in "[A-Za-z0-9._-]{1,64}",
        raw_id in 1_u32..=u32::MAX,
        fmt_idx in 0_u8..3_u8,
        width in 1_u32..4096_u32,
        height in 1_u32..4096_u32,
    ) {
        let Some(image_id) = NonZeroU32::new(raw_id) else {
            return Err(TestCaseError::fail("raw_id in 1..=u32::MAX must be non-zero"));
        };
        let (format, fmt_key) = pixel_format_at(fmt_idx);
        let name = if leading_slash {
            format!("/{body}")
        } else {
            body
        };

        let Ok(transfer) = ShmTransfer::encode(image_id, format, width, height, &name) else {
            return Err(TestCaseError::fail("valid POSIX shm name must encode"));
        };
        prop_assert_eq!(transfer.name.as_str(), name.as_str());
        prop_assert_eq!(
            ShmTransfer::STEPS,
            [
                ShmStep::WriteObject,
                ShmStep::SendSequence,
                ShmStep::TerminalReadsAndUnlinks,
                ShmStep::RetireName,
            ]
        );

        let expected_prefix = format!(
            "\x1b_Ga=t,f={fmt_key},t=s,s={width},v={height},i={image_id};"
        );
        let Some(rest) = transfer.sequence.strip_prefix(&expected_prefix) else {
            return Err(TestCaseError::fail("sequence missing expected APC header"));
        };
        let Some(encoded_payload) = rest.strip_suffix("\x1b\\") else {
            return Err(TestCaseError::fail("sequence missing ST terminator"));
        };
        let Ok(decoded_bytes) = base64::engine::general_purpose::STANDARD.decode(encoded_payload) else {
            return Err(TestCaseError::fail("payload must be valid standard base64"));
        };
        prop_assert_eq!(decoded_bytes.as_slice(), name.as_bytes());

        let nested = format!("{name}/nested");
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, format, width, height, &nested),
            Err(FastpathError::InvalidShmName(_))
        ));
    }

    #[test]
    fn prop_frame_rect_bounds_and_frame_update_sync_bracketing(
        raw_id in 1_u32..=u32::MAX,
        fmt_idx in 0_u8..3_u8,
        root_w in 1_u32..2048_u32,
        root_h in 1_u32..2048_u32,
        x in 0_u32..2048_u32,
        y in 0_u32..2048_u32,
        width in 0_u32..2048_u32,
        height in 0_u32..2048_u32,
        frame_no in 1_u32..1000_u32,
        sync in any::<bool>(),
    ) {
        let Some(image_id) = NonZeroU32::new(raw_id) else {
            return Err(TestCaseError::fail("raw_id must be non-zero"));
        };
        let (format, _) = pixel_format_at(fmt_idx);
        let rect = FrameRect { x, y, width, height };
        let valid = width > 0
            && height > 0
            && x.checked_add(width).is_some_and(|end| end <= root_w)
            && y.checked_add(height).is_some_and(|end| end <= root_h);

        let update = encode_frame_update(
            image_id,
            format,
            root_w,
            root_h,
            rect,
            frame_no,
            "AAAA",
            sync,
        );
        if valid {
            let Ok(frame_seq) = encode_frame(image_id, format, root_w, root_h, rect, "AAAA") else {
                return Err(TestCaseError::fail("valid rect must encode frame"));
            };
            let compose_seq = encode_compose(image_id, frame_no, x, y);
            let expected = if sync {
                format!("{SYNC_BEGIN}{frame_seq}{compose_seq}{SYNC_END}")
            } else {
                format!("{frame_seq}{compose_seq}")
            };
            prop_assert_eq!(update, Ok(expected));
        } else {
            prop_assert!(matches!(update, Err(FastpathError::InvalidRect(_))));
        }
    }

    #[test]
    fn prop_parse_key_event_roundtrip_and_modifier_decoding(
        key_code in 1_u32..0x10_FFFF_u32,
        shifted_code in proptest::option::of(1_u32..0x10_FFFF_u32),
        modifiers in any::<u8>(),
        kind_idx in 0_u8..3_u8,
    ) {
        let (kind, event_num) = key_event_kind_at(kind_idx);
        let encoded_mod = u32::from(modifiers).saturating_add(1);
        let key_part = match shifted_code {
            Some(shifted) => format!("{key_code}:{shifted}"),
            None => format!("{key_code}"),
        };
        let seq = format!("\x1b[{key_part};{encoded_mod}:{event_num}u");
        let parsed = parse_key_event(seq.as_bytes());
        prop_assert_eq!(
            parsed,
            Some(KeyEvent {
                key_code,
                shifted_code,
                modifiers,
                kind,
            })
        );
    }

    #[test]
    fn prop_parse_placeholder_reply_validates_query_id_and_flags(
        raw_query_id in 1_u32..=u32::MAX,
        raw_other_id in 1_u32..=u32::MAX,
        unicode_placeholders in any::<bool>(),
        unchanged_cursor in any::<bool>(),
        swap_order in any::<bool>(),
    ) {
        let Some(query_id) = NonZeroU32::new(raw_query_id) else {
            return Err(TestCaseError::fail("raw_query_id must be non-zero"));
        };
        let Some(other_id) = NonZeroU32::new(raw_other_id) else {
            return Err(TestCaseError::fail("raw_other_id must be non-zero"));
        };
        let u_val = u8::from(unicode_placeholders);
        let c_val = u8::from(unchanged_cursor);
        let reply = if swap_order {
            format!("\x1b_GC={c_val},U={u_val},e=T,i={query_id};OK\x1b\\")
        } else {
            format!("\x1b_Gi={query_id},e=T,U={u_val},C={c_val};OK\x1b\\")
        };

        prop_assert_eq!(
            parse_placeholder_reply(reply.as_bytes(), query_id),
            Some(PlaceholderSupport {
                unicode_placeholders,
                unchanged_cursor,
            })
        );
        if other_id != query_id {
            prop_assert!(parse_placeholder_reply(reply.as_bytes(), other_id).is_none());
        }
    }
}

#[test]
fn boundary_shm_name_limits_and_rect_u32_overflow() {
    let Some(id) = NonZeroU32::new(7) else {
        return;
    };
    let max_valid = format!("/{}", "a".repeat(254));
    assert_eq!(max_valid.len(), 255);
    assert!(ShmTransfer::encode(id, PixelFormat::Rgba, 16, 16, &max_valid).is_ok());

    let too_long = format!("/{}", "a".repeat(255));
    assert_eq!(too_long.len(), 256);
    for invalid in ["", "/", "/a\nb", "/a\x1bb", too_long.as_str()] {
        assert!(matches!(
            ShmTransfer::encode(id, PixelFormat::Rgba, 16, 16, invalid),
            Err(FastpathError::InvalidShmName(_))
        ));
    }

    let overflow_rect = FrameRect {
        x: u32::MAX,
        y: 0,
        width: 1,
        height: 1,
    };
    assert!(matches!(
        encode_frame(id, PixelFormat::Png, u32::MAX, 1, overflow_rect, "AAAA"),
        Err(FastpathError::InvalidRect(_))
    ));
}

#[test]
fn boundary_sync_reply_keyboard_flags_and_virtual_placement() {
    assert_eq!(SYNC_QUERY, "\x1b[?2026$p");
    assert_eq!(POP_KEYBOARD_FLAGS, "\x1b[<u");
    assert_eq!(push_keyboard_flags(0), "\x1b[>0u");
    assert_eq!(push_keyboard_flags(31), "\x1b[>31u");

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
    assert!(parse_sync_reply(b"\x1b[?2026;5$y").is_none());
    assert!(parse_sync_reply(b"\x1b[?2027;1$y").is_none());

    if let (Some(id), Some(cols), Some(rows)) =
        (NonZeroU32::new(9), NonZeroU32::new(4), NonZeroU32::new(2))
    {
        assert_eq!(
            encode_placeholder_query(id),
            "\x1b_Ga=q,i=9,e=T,U=1,C=1\x1b\\"
        );
        assert_eq!(
            encode_virtual_placement(id, cols, rows),
            "\x1b_Ga=p,U=1,i=9,c=4,r=2,q=2\x1b\\"
        );
    }
}
