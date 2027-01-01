//! Property-based edge-case tests for `id_worlds::kitty_fastpath` (#20785).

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
use proptest::test_runner::TestCaseError;

fn nonzero(raw: u32) -> Result<NonZeroU32, TestCaseError> {
    NonZeroU32::new(raw).ok_or_else(|| TestCaseError::fail("expected non-zero u32"))
}

fn pixel_format_strategy() -> impl Strategy<Value = PixelFormat> {
    prop_oneof![
        Just(PixelFormat::Png),
        Just(PixelFormat::Rgba),
        Just(PixelFormat::Rgb),
    ]
}

fn format_key(fmt: PixelFormat) -> u8 {
    match fmt {
        PixelFormat::Png => 100,
        PixelFormat::Rgba => 32,
        PixelFormat::Rgb => 24,
    }
}

proptest! {
    #[test]
    fn shm_transfer_validate_and_encode_boundaries(
        raw_id in 1_u32..=u32::MAX,
        fmt in pixel_format_strategy(),
        width in any::<u32>(),
        height in any::<u32>(),
        leading_slash in any::<bool>(),
        body in "[A-Za-z0-9._-]{1,254}",
    ) {
        let image_id = nonzero(raw_id)?;
        let name = if leading_slash {
            format!("/{body}")
        } else {
            body.clone()
        };
        let transfer = ShmTransfer::encode(image_id, fmt, width, height, &name)
            .map_err(|err| TestCaseError::fail(format!("valid shm name rejected: {err}")))?;
        prop_assert_eq!(&transfer.name, &name);
        let expected_b64 = base64::engine::general_purpose::STANDARD.encode(name.as_bytes());
        let expected_seq = format!(
            "\x1b_Ga=t,f={},t=s,s={width},v={height},i={image_id};{expected_b64}\x1b\\",
            format_key(fmt)
        );
        prop_assert_eq!(transfer.sequence, expected_seq);
        prop_assert_eq!(
            ShmTransfer::STEPS,
            [
                ShmStep::WriteObject,
                ShmStep::SendSequence,
                ShmStep::TerminalReadsAndUnlinks,
                ShmStep::RetireName,
            ]
        );

        // Overlong (>255 bytes), empty, bare slash, interior slash, and control chars must fail.
        let overlong = "a".repeat(256);
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, fmt, width, height, &overlong),
            Err(FastpathError::InvalidShmName(_))
        ));
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, fmt, width, height, ""),
            Err(FastpathError::InvalidShmName(_))
        ));
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, fmt, width, height, "/"),
            Err(FastpathError::InvalidShmName(_))
        ));
        let interior_slash = format!("/{body}/nested");
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, fmt, width, height, &interior_slash),
            Err(FastpathError::InvalidShmName(_))
        ));
        let with_ctrl = format!("/{body}\n");
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, fmt, width, height, &with_ctrl),
            Err(FastpathError::InvalidShmName(_))
        ));
    }

    #[test]
    fn frame_rect_overflow_and_bounds_checked(
        raw_id in 1_u32..=u32::MAX,
        fmt in pixel_format_strategy(),
        root_w in 1_u32..=4096,
        root_h in 1_u32..=4096,
        x in 0_u32..=4095,
        y in 0_u32..=4095,
        w in 1_u32..=4096,
        h in 1_u32..=4096,
        frame_no in any::<u32>(),
        sync in any::<bool>(),
        payload in "[A-Za-z0-9+/=]{0,32}",
    ) {
        let image_id = nonzero(raw_id)?;
        let rx = x % root_w;
        let ry = y % root_h;
        let rw = 1 + (w % (root_w - rx));
        let rh = 1 + (h % (root_h - ry));
        let valid_rect = FrameRect {
            x: rx,
            y: ry,
            width: rw,
            height: rh,
        };

        let frame = encode_frame(image_id, fmt, root_w, root_h, valid_rect, &payload)
            .map_err(|err| TestCaseError::fail(format!("valid rect rejected: {err}")))?;
        let compose = encode_compose(image_id, frame_no, rx, ry);
        let update = encode_frame_update(
            image_id,
            fmt,
            root_w,
            root_h,
            valid_rect,
            frame_no,
            &payload,
            sync,
        )
        .map_err(|err| TestCaseError::fail(format!("valid frame update rejected: {err}")))?;

        let expected_update = if sync {
            format!("{SYNC_BEGIN}{frame}{compose}{SYNC_END}")
        } else {
            format!("{frame}{compose}")
        };
        prop_assert_eq!(update, expected_update);

        // Overflowing x + width or y + height must be rejected cleanly without wrapping.
        let overflow_x = FrameRect {
            x: u32::MAX,
            y: 0,
            width: 1,
            height: 1,
        };
        prop_assert!(matches!(
            encode_frame(image_id, fmt, u32::MAX, u32::MAX, overflow_x, &payload),
            Err(FastpathError::InvalidRect(_))
        ));
        prop_assert!(matches!(
            encode_frame_update(
                image_id,
                fmt,
                u32::MAX,
                u32::MAX,
                overflow_x,
                frame_no,
                &payload,
                sync,
            ),
            Err(FastpathError::InvalidRect(_))
        ));

        let overflow_y = FrameRect {
            x: 0,
            y: u32::MAX,
            width: 1,
            height: 1,
        };
        prop_assert!(matches!(
            encode_frame(image_id, fmt, u32::MAX, u32::MAX, overflow_y, &payload),
            Err(FastpathError::InvalidRect(_))
        ));

        // Zero width or height must always fail.
        let zero_w = FrameRect {
            x: 0,
            y: 0,
            width: 0,
            height: 1,
        };
        let zero_h = FrameRect {
            x: 0,
            y: 0,
            width: 1,
            height: 0,
        };
        prop_assert!(matches!(
            encode_frame(image_id, fmt, root_w, root_h, zero_w, &payload),
            Err(FastpathError::InvalidRect(_))
        ));
        prop_assert!(matches!(
            encode_frame(image_id, fmt, root_w, root_h, zero_h, &payload),
            Err(FastpathError::InvalidRect(_))
        ));
    }

    #[test]
    fn placeholder_reply_permutation_and_128_byte_cap(
        raw_id in 1_u32..=u32::MAX,
        cols in 1_u32..=u32::MAX,
        rows in 1_u32..=u32::MAX,
        u_flag in prop::option::of(any::<bool>()),
        c_flag in prop::option::of(any::<bool>()),
        reverse_order in any::<bool>(),
    ) {
        let query_id = nonzero(raw_id)?;
        let nz_cols = nonzero(cols)?;
        let nz_rows = nonzero(rows)?;

        prop_assert_eq!(
            encode_placeholder_query(query_id),
            format!("\x1b_Ga=q,i={query_id},e=T,U=1,C=1\x1b\\")
        );
        prop_assert_eq!(
            encode_virtual_placement(query_id, nz_cols, nz_rows),
            format!("\x1b_Ga=p,U=1,i={query_id},c={nz_cols},r={nz_rows},q=2\x1b\\")
        );

        let mut params = vec![format!("i={query_id}"), "e=T".to_owned()];
        if let Some(u) = u_flag {
            params.push(format!("U={}", u8::from(u)));
        }
        if let Some(c) = c_flag {
            params.push(format!("C={}", u8::from(c)));
        }
        if reverse_order {
            params.reverse();
        }
        let frame = format!("\x1b_G{};OK\x1b\\", params.join(","));
        prop_assert_eq!(
            parse_placeholder_reply(frame.as_bytes(), query_id),
            Some(PlaceholderSupport {
                unicode_placeholders: u_flag.unwrap_or(false),
                unchanged_cursor: c_flag.unwrap_or(false),
            })
        );

        // Duplicate key or unknown key or non-OK status must be rejected.
        let dup_u = format!("\x1b_Gi={query_id},e=T,U=1,U=0;OK\x1b\\");
        prop_assert_eq!(parse_placeholder_reply(dup_u.as_bytes(), query_id), None);
        let unknown_key = format!("\x1b_Gi={query_id},e=T,X=1;OK\x1b\\");
        prop_assert_eq!(parse_placeholder_reply(unknown_key.as_bytes(), query_id), None);
        let err_status = format!("\x1b_Gi={query_id},e=T,U=1;ENOENT\x1b\\");
        prop_assert_eq!(parse_placeholder_reply(err_status.as_bytes(), query_id), None);

        // Frames strictly longer than 128 bytes must be rejected immediately.
        let over_cap = vec![b'x'; 129];
        prop_assert_eq!(parse_placeholder_reply(&over_cap, query_id), None);
    }

    #[test]
    fn sync_reply_variants_and_rejection(
        status_code in 0_u8..=4,
        other_mode in (0_u32..=10_000).prop_filter("mode != 2026", |m| *m != 2026),
        bad_status in 5_u8..=255,
    ) {
        prop_assert_eq!(SYNC_QUERY, "\x1b[?2026$p");
        let valid = format!("\x1b[?2026;{status_code}$y");
        let expected = match status_code {
            0 => SyncSupport::NotRecognised,
            1 => SyncSupport::Set,
            2 => SyncSupport::Reset,
            3 => SyncSupport::PermanentlySet,
            _ => SyncSupport::PermanentlyReset,
        };
        prop_assert_eq!(parse_sync_reply(valid.as_bytes()), Some(expected));

        let wrong_mode = format!("\x1b[?{other_mode};{status_code}$y");
        prop_assert_eq!(parse_sync_reply(wrong_mode.as_bytes()), None);

        let invalid_status = format!("\x1b[?2026;{bad_status}$y");
        prop_assert_eq!(parse_sync_reply(invalid_status.as_bytes()), None);
        prop_assert_eq!(parse_sync_reply(&[0x1b, b'[', b'?', 0xff, b'$', b'y']), None);
    }

    #[test]
    fn key_event_alternates_modifiers_and_saturation(
        key_code in any::<u32>(),
        shifted_code in prop::option::of(any::<u32>()),
        base_code in prop::option::of(any::<u32>()),
        encoded_mod in 0_u32..=256,
        event_code in prop::option::of(1_u8..=3),
        flags in any::<u8>(),
        overflow_mod in 257_u32..=10_000,
    ) {
        prop_assert_eq!(push_keyboard_flags(flags), format!("\x1b[>{flags}u"));
        prop_assert_eq!(POP_KEYBOARD_FLAGS, "\x1b[<u");

        let key_part = match (shifted_code, base_code) {
            (Some(s), Some(b)) => format!("{key_code}:{s}:{b}"),
            (Some(s), None) => format!("{key_code}:{s}"),
            (None, Some(b)) => format!("{key_code}::{b}"),
            (None, None) => format!("{key_code}"),
        };
        let mod_part = match event_code {
            Some(ev) => format!("{encoded_mod}:{ev}"),
            None => format!("{encoded_mod}"),
        };
        let seq = format!("\x1b[{key_part};{mod_part}u");
        let expected_mods = u8::try_from(encoded_mod.saturating_sub(1))
            .map_err(|err| TestCaseError::fail(format!("modifier conversion failed: {err}")))?;
        let expected_kind = match event_code {
            None | Some(1) => KeyEventKind::Press,
            Some(2) => KeyEventKind::Repeat,
            Some(3) => KeyEventKind::Release,
            Some(_) => return Err(TestCaseError::fail("unexpected event_code")),
        };
        prop_assert_eq!(
            parse_key_event(seq.as_bytes()),
            Some(KeyEvent {
                key_code,
                shifted_code,
                modifiers: expected_mods,
                kind: expected_kind,
            })
        );

        // Encoded modifier > 256 must fail u8::try_from cleanly.
        let too_large_mod = format!("\x1b[{key_code};{overflow_mod}:1u");
        prop_assert_eq!(parse_key_event(too_large_mod.as_bytes()), None);

        // Unknown event type (0 or 4) and extra semicolon/colon fields must return None.
        let bad_event_0 = format!("\x1b[{key_code};1:0u");
        let bad_event_4 = format!("\x1b[{key_code};1:4u");
        let extra_semi = format!("\x1b[{key_code};1:1;extrau");
        let extra_colon = format!("\x1b[{key_code}:1:2:3;1u");
        prop_assert_eq!(parse_key_event(bad_event_0.as_bytes()), None);
        prop_assert_eq!(parse_key_event(bad_event_4.as_bytes()), None);
        prop_assert_eq!(parse_key_event(extra_semi.as_bytes()), None);
        prop_assert_eq!(parse_key_event(extra_colon.as_bytes()), None);
    }
}
