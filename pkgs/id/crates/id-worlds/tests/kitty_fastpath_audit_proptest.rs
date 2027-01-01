//! Property-based tests for `id_worlds::kitty_fastpath`.

use std::num::NonZeroU32;

use base64::Engine as _;
use id_worlds::kitty_fastpath::{
    FastpathError, FrameRect, PixelFormat, PlaceholderSupport, ShmStep, ShmTransfer,
    encode_compose, encode_frame, encode_placeholder_query, encode_virtual_placement,
    parse_placeholder_reply,
};
use proptest::prelude::*;

fn pixel_format_strategy() -> impl Strategy<Value = PixelFormat> {
    prop_oneof![
        Just(PixelFormat::Png),
        Just(PixelFormat::Rgba),
        Just(PixelFormat::Rgb),
    ]
}

fn non_zero_u32_strategy() -> impl Strategy<Value = NonZeroU32> {
    (1_u32..=u32::MAX).prop_filter_map("non-zero u32", NonZeroU32::new)
}

proptest! {
    #[test]
    fn shm_transfer_encodes_valid_names_and_round_trips_base64_payload(
        image_id in non_zero_u32_strategy(),
        format in pixel_format_strategy(),
        width in 1_u32..8192,
        height in 1_u32..8192,
        leading_slash in any::<bool>(),
        body in "[a-zA-Z0-9._-]{1,64}",
    ) {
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
        prop_assert!(transfer.sequence.starts_with("\x1b_Ga=t,"));
        prop_assert!(transfer.sequence.ends_with("\x1b\\"));

        let Some(inner) = transfer
            .sequence
            .strip_prefix("\x1b_G")
            .and_then(|s| s.strip_suffix("\x1b\\"))
        else {
            return Err(TestCaseError::fail("APC framing must be present"));
        };
        let Some((_params, b64)) = inner.split_once(';') else {
            return Err(TestCaseError::fail("APC payload delimiter must be present"));
        };
        let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(b64) else {
            return Err(TestCaseError::fail("encoded shm name must be valid base64"));
        };
        prop_assert_eq!(decoded, name.as_bytes());
    }

    #[test]
    fn shm_transfer_rejects_invalid_posix_names(
        image_id in non_zero_u32_strategy(),
        format in pixel_format_strategy(),
        prefix in "[a-z0-9]{1,16}",
        suffix in "[a-z0-9]{1,16}",
        ctrl in prop_oneof![Just('\0'), Just('\n'), Just('\r'), Just('\x1b')],
        extra_len in 1_usize..32,
    ) {
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, format, 16, 16, ""),
            Err(FastpathError::InvalidShmName(_))
        ));
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, format, 16, 16, "/"),
            Err(FastpathError::InvalidShmName(_))
        ));
        let interior_slash = format!("/{prefix}/{suffix}");
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, format, 16, 16, &interior_slash),
            Err(FastpathError::InvalidShmName(_))
        ));
        let with_ctrl = format!("/{prefix}{ctrl}{suffix}");
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, format, 16, 16, &with_ctrl),
            Err(FastpathError::InvalidShmName(_))
        ));
        let too_long = format!("/{}", "a".repeat(255 + extra_len));
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, format, 16, 16, &too_long),
            Err(FastpathError::InvalidShmName(_))
        ));
    }

    #[test]
    fn encode_frame_enforces_rect_bounds_and_overflow_safety(
        image_id in non_zero_u32_strategy(),
        format in pixel_format_strategy(),
        root_w in 1_u32..4096,
        root_h in 1_u32..4096,
        x in 0_u32..4096,
        y in 0_u32..4096,
        w in 0_u32..4096,
        h in 0_u32..4096,
    ) {
        let rect = FrameRect {
            x,
            y,
            width: w,
            height: h,
        };
        let expected_ok = w > 0
            && h > 0
            && x.checked_add(w).is_some_and(|end| end <= root_w)
            && y.checked_add(h).is_some_and(|end| end <= root_h);

        let res = encode_frame(image_id, format, root_w, root_h, rect, "AAAA");
        prop_assert_eq!(res.is_ok(), expected_ok);
        if let Ok(seq) = res {
            prop_assert!(seq.starts_with("\x1b_Ga=f,"));
            prop_assert!(seq.ends_with(";AAAA\x1b\\"));
        }

        // Overflowing x + width near u32::MAX must never wrap and succeed.
        let overflow_rect = FrameRect {
            x: u32::MAX,
            y: 0,
            width: 1,
            height: 1,
        };
        prop_assert!(matches!(
            encode_frame(image_id, format, u32::MAX, u32::MAX, overflow_rect, "AAAA"),
            Err(FastpathError::InvalidRect(_))
        ));
    }

    #[test]
    fn compose_query_and_virtual_placement_have_exact_apc_framing(
        image_id in non_zero_u32_strategy(),
        frame_number in any::<u32>(),
        x in any::<u32>(),
        y in any::<u32>(),
        cols in non_zero_u32_strategy(),
        rows in non_zero_u32_strategy(),
    ) {
        let compose = encode_compose(image_id, frame_number, x, y);
        prop_assert_eq!(
            compose,
            format!("\x1b_Ga=c,i={image_id},r={frame_number},x={x},y={y}\x1b\\")
        );

        let query = encode_placeholder_query(image_id);
        prop_assert_eq!(query, format!("\x1b_Ga=q,i={image_id},e=T,U=1,C=1\x1b\\"));

        let vplace = encode_virtual_placement(image_id, cols, rows);
        prop_assert_eq!(
            vplace,
            format!("\x1b_Ga=p,U=1,i={image_id},c={cols},r={rows},q=2\x1b\\")
        );
    }

    #[test]
    fn parse_placeholder_reply_decodes_flags_and_rejects_mismatched_or_malformed(
        query_id in non_zero_u32_strategy(),
        other_id in non_zero_u32_strategy(),
        u_flag in prop::option::of(any::<bool>()),
        c_flag in prop::option::of(any::<bool>()),
        garbage in prop::collection::vec(any::<u8>(), 0..200),
    ) {
        let mut parts = vec![format!("i={query_id}"), "e=T".to_owned()];
        if let Some(u) = u_flag {
            parts.push(format!("U={}", u8::from(u)));
        }
        if let Some(c) = c_flag {
            parts.push(format!("C={}", u8::from(c)));
        }
        let frame = format!("\x1b_G{};OK\x1b\\", parts.join(","));
        prop_assert_eq!(
            parse_placeholder_reply(frame.as_bytes(), query_id),
            Some(PlaceholderSupport {
                unicode_placeholders: u_flag.unwrap_or(false),
                unchanged_cursor: c_flag.unwrap_or(false),
            })
        );

        // Wrong query_id is rejected.
        if other_id != query_id {
            prop_assert_eq!(parse_placeholder_reply(frame.as_bytes(), other_id), None);
        }

        // Duplicate key is rejected.
        let dup_frame = format!("\x1b_Gi={query_id},e=T,U=1,U=1;OK\x1b\\");
        prop_assert_eq!(parse_placeholder_reply(dup_frame.as_bytes(), query_id), None);

        // Non-OK status is rejected.
        let err_frame = format!("\x1b_Gi={query_id},e=T,U=1;EINVAL\x1b\\");
        prop_assert_eq!(parse_placeholder_reply(err_frame.as_bytes(), query_id), None);

        // Over-length frame (> 128 bytes) is rejected.
        let oversized = vec![b'A'; 129];
        prop_assert_eq!(parse_placeholder_reply(&oversized, query_id), None);

        // Arbitrary bytes never panic.
        let _ = parse_placeholder_reply(&garbage, query_id);
    }
}
