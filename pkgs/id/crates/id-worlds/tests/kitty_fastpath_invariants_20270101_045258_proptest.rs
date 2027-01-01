//! Property-based invariant tests for `kitty_fastpath` (#20785).
//!
//! Exercises `ShmTransfer::encode` POSIX name validation and lifecycle contract,
//! `encode_frame` checked rectangle bounds, `encode_compose` /
//! `encode_placeholder_query` / `encode_virtual_placement` formatting, and
//! `parse_placeholder_reply` correlation, flag parsing, and strict rejection.

use std::num::NonZeroU32;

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

fn valid_shm_name_strategy() -> impl Strategy<Value = String> {
    (any::<bool>(), "[a-zA-Z0-9._-]{1,64}").prop_map(|(leading_slash, body)| {
        if leading_slash {
            format!("/{body}")
        } else {
            body
        }
    })
}

proptest! {
    #[test]
    fn shm_transfer_valid_names_and_invalid_name_refusals(
        id_raw in 1_u32..=u32::MAX,
        format in pixel_format_strategy(),
        width in any::<u32>(),
        height in any::<u32>(),
        name in valid_shm_name_strategy(),
        bad_suffix in "[a-z]{1,8}",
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

        let image_id = match NonZeroU32::new(id_raw) {
            Some(id) => id,
            None => return Ok(()),
        };

        let transfer = match ShmTransfer::encode(image_id, format, width, height, &name) {
            Ok(t) => t,
            Err(err) => {
                prop_assert!(false, "valid shm name {name:?} rejected: {err:?}");
                return Ok(());
            }
        };
        prop_assert_eq!(&transfer.name, &name);
        prop_assert!(transfer.sequence.starts_with("\x1b_Ga=t,"));
        prop_assert!(transfer.sequence.contains(",t=s,"));
        prop_assert!(transfer.sequence.ends_with("\x1b\\"));

        // Empty, lone slash, nested slash, control char, and >255-byte names must fail.
        for bad in [
            String::new(),
            String::from("/"),
            format!("/{bad_suffix}/{bad_suffix}"),
            format!("bad\n{bad_suffix}"),
            "a".repeat(256),
        ] {
            prop_assert!(matches!(
                ShmTransfer::encode(image_id, format, width, height, &bad),
                Err(FastpathError::InvalidShmName(_))
            ));
        }
    }

    #[test]
    fn encode_frame_rect_bounds_and_overflow_safety(
        id_raw in 1_u32..=u32::MAX,
        format in pixel_format_strategy(),
        root_w in 1_u32..=4096_u32,
        root_h in 1_u32..=4096_u32,
        x in any::<u32>(),
        y in any::<u32>(),
        width in any::<u32>(),
        height in any::<u32>(),
    ) {
        let image_id = match NonZeroU32::new(id_raw) {
            Some(id) => id,
            None => return Ok(()),
        };
        let rect = FrameRect {
            x,
            y,
            width,
            height,
        };
        let expected_ok = width > 0
            && height > 0
            && x.checked_add(width).is_some_and(|end| end <= root_w)
            && y.checked_add(height).is_some_and(|end| end <= root_h);

        let res = encode_frame(image_id, format, root_w, root_h, rect, "AAAA");
        if expected_ok {
            match res {
                Ok(seq) => {
                    prop_assert!(seq.starts_with("\x1b_Ga=f,"));
                    prop_assert!(seq.ends_with(";AAAA\x1b\\"));
                }
                Err(err) => prop_assert!(false, "valid rect rejected: {err:?}"),
            }
        } else {
            prop_assert!(matches!(res, Err(FastpathError::InvalidRect(_))));
        }

        let compose = encode_compose(image_id, 1, x, y);
        prop_assert!(compose.starts_with("\x1b_Ga=c,"));
        prop_assert!(compose.ends_with("\x1b\\"));
        let virt = encode_virtual_placement(image_id, image_id, image_id);
        prop_assert!(virt.starts_with("\x1b_Ga=p,U=1,"));
        prop_assert!(virt.ends_with("\x1b\\"));
    }

    #[test]
    fn placeholder_reply_roundtrip_correlation_and_rejection(
        id_raw in 1_u32..=u32::MAX,
        other_raw in 1_u32..=u32::MAX,
        unicode in any::<bool>(),
        cursor in any::<bool>(),
    ) {
        let query_id = match NonZeroU32::new(id_raw) {
            Some(id) => id,
            None => return Ok(()),
        };
        let query = encode_placeholder_query(query_id);
        prop_assert!(query.starts_with("\x1b_Ga=q,"));
        prop_assert!(query.ends_with("\x1b\\"));

        let u_flag = u8::from(unicode);
        let c_flag = u8::from(cursor);
        let reply = format!("\x1b_Gi={query_id},e=T,U={u_flag},C={c_flag};OK\x1b\\");
        prop_assert_eq!(
            parse_placeholder_reply(reply.as_bytes(), query_id),
            Some(PlaceholderSupport {
                unicode_placeholders: unicode,
                unchanged_cursor: cursor,
            })
        );

        // Missing U and C defaults to unsupported (false, false).
        let bare_ok = format!("\x1b_Gi={query_id},e=T;OK\x1b\\");
        prop_assert_eq!(
            parse_placeholder_reply(bare_ok.as_bytes(), query_id),
            Some(PlaceholderSupport::default())
        );

        // Non-OK status, oversized frame, and wrong query_id return None.
        let err_reply = format!("\x1b_Gi={query_id},e=T,U={u_flag},C={c_flag};ENOENT\x1b\\");
        prop_assert_eq!(parse_placeholder_reply(err_reply.as_bytes(), query_id), None);

        let oversized = vec![b'x'; 129];
        prop_assert_eq!(parse_placeholder_reply(&oversized, query_id), None);

        if let Some(other_id) = NonZeroU32::new(other_raw) {
            if other_id != query_id {
                prop_assert_eq!(parse_placeholder_reply(reply.as_bytes(), other_id), None);
            }
        }
    }
}
