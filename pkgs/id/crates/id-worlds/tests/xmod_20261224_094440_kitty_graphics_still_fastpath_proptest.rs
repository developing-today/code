//! Cross-module property-based tests for `kitty_graphics`, `kitty_still`,
//! and `kitty_fastpath` (`id-worlds` audit batch `20261224-094440`).

use std::borrow::Cow;
use std::collections::HashMap;
use std::num::NonZeroU32;

use base64::Engine as _;
use id_worlds::kitty_fastpath::{
    FastpathError, FrameRect, PixelFormat, PlaceholderSupport, ShmStep, ShmTransfer,
    encode_compose, encode_frame, encode_placeholder_query, encode_virtual_placement,
    parse_placeholder_reply,
};
use id_worlds::kitty_graphics::{
    Action, GraphicsGate, PayloadClass, Placement, StillPayload, encode_delete, encode_placement,
    encode_query,
};
use id_worlds::kitty_still::{
    CellBudget, FALLBACK_CELL_HEIGHT_PX, FALLBACK_CELL_WIDTH_PX, StillLookupError, StillSource,
    lookup_still,
};
use proptest::prelude::*;

#[derive(Debug, Default)]
struct MapStillSource {
    blobs: HashMap<blake3::Hash, Vec<u8>>,
}

impl StillSource for MapStillSource {
    fn still_asset(&self, content: &blake3::Hash) -> Option<Cow<'_, [u8]>> {
        self.blobs
            .get(content)
            .map(|bytes| Cow::Borrowed(bytes.as_slice()))
    }
}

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

    /// `PayloadClass::query_id` and `PayloadClass::from_query_id` form a bijection,
    /// and `GraphicsGate` fails closed unless kitty graphics are enabled and an
    /// outstanding query receives an exact `OK` reply.
    #[test]
    fn prop_graphics_gate_state_machine_and_query_bijection(
        class in arb_payload_class(),
        image_raw in 1u32..=10_000u32,
        other_id in 100u32..=500u32,
        accept_reply in any::<bool>(),
    ) {
        let qid = class.query_id();
        prop_assert_eq!(PayloadClass::from_query_id(qid), Some(class));
        prop_assert_eq!(PayloadClass::from_query_id(other_id), None);

        let image_id = NonZeroU32::new(image_raw)
            .ok_or_else(|| TestCaseError::fail("non-zero image id expected"))?;
        let raw_rgba = [1u8, 2, 3, 4];
        let payload = StillPayload::Rgba {
            data: &raw_rgba,
            width: 1,
            height: 1,
            compress: matches!(class, PayloadClass::RgbaZlib),
        };

        // Disabled gate never emits queries, ignores replies, and suppresses output.
        let mut disabled = GraphicsGate::new(false);
        prop_assert_eq!(disabled.query(class), None);
        let ok_body = format!("Gi={qid};OK");
        prop_assert!(!disabled.observe_reply(ok_body.as_bytes()));
        prop_assert!(!disabled.accepts(class));
        let encoded_disabled = disabled
            .encode_still(image_id, payload, Action::Store)
            .map_err(|err| TestCaseError::fail(format!("disabled encode error: {err}")))?;
        prop_assert_eq!(encoded_disabled, None);

        // Enabled gate requires an outstanding query before consuming a reply.
        let mut enabled = GraphicsGate::new(true);
        prop_assert!(!enabled.observe_reply(ok_body.as_bytes()));
        prop_assert!(!enabled.accepts(class));

        let query_seq = enabled.query(class);
        prop_assert_eq!(query_seq.as_deref(), Some(encode_query(class)));

        let reply_body = if accept_reply {
            format!("Gi={qid};OK")
        } else {
            format!("Gi={qid};ENOTSUP")
        };
        prop_assert!(enabled.observe_reply(reply_body.as_bytes()));
        prop_assert_eq!(enabled.accepts(class), accept_reply);

        // Re-querying closes the class again until answered.
        prop_assert!(enabled.query(class).is_some());
        prop_assert!(!enabled.accepts(class));
    }

    /// `CellBudget` falls back to default cell pixel dimensions whenever `cell_px`
    /// is missing or has a zero axis, and `pixel_box` matches saturating products.
    #[test]
    fn prop_cell_budget_fallback_and_pixel_box_bounds(
        columns in any::<u16>(),
        rows in any::<u16>(),
        cell_px in prop_oneof![
            Just(None),
            (0u16..=64u16, 0u16..=64u16).prop_map(Some),
        ],
    ) {
        let budget = CellBudget {
            columns,
            rows,
            cell_px,
        };
        let (cw, ch) = budget.cell_size();
        match cell_px {
            Some((w, h)) if w > 0 && h > 0 => {
                prop_assert_eq!((cw, ch), (u32::from(w), u32::from(h)));
            }
            _ => {
                prop_assert_eq!(
                    (cw, ch),
                    (
                        u32::from(FALLBACK_CELL_WIDTH_PX),
                        u32::from(FALLBACK_CELL_HEIGHT_PX),
                    )
                );
            }
        }
        let (pw, ph) = budget.pixel_box();
        prop_assert_eq!(pw, u32::from(columns).saturating_mul(cw));
        prop_assert_eq!(ph, u32::from(rows).saturating_mul(ch));
    }

    /// `lookup_still` enforces content-addressed BLAKE3 integrity, refusing missing
    /// entries and tampered bytes while returning exact slices for valid assets.
    #[test]
    fn prop_lookup_still_verifies_blake3_integrity(
        asset in prop::collection::vec(any::<u8>(), 1..=256),
        flip_idx in any::<usize>(),
    ) {
        let digest = blake3::hash(&asset);
        let empty = MapStillSource::default();
        prop_assert_eq!(lookup_still(&empty, &digest), Err(StillLookupError::Missing(digest)));

        let mut valid_source = MapStillSource::default();
        valid_source.blobs.insert(digest, asset.clone());
        let fetched = lookup_still(&valid_source, &digest)
            .map_err(|err| TestCaseError::fail(format!("valid lookup failed: {err}")))?;
        prop_assert_eq!(fetched.as_ref(), asset.as_slice());

        let mut tampered = asset;
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0x5A;
        let tampered_hash = blake3::hash(&tampered);
        let mut bad_source = MapStillSource::default();
        bad_source.blobs.insert(digest, tampered);
        prop_assert_eq!(
            lookup_still(&bad_source, &digest),
            Err(StillLookupError::HashMismatch {
                expected: digest,
                actual: tampered_hash,
            })
        );
    }

    /// `ShmTransfer::encode` enforces POSIX shared-memory naming rules and encodes
    /// the exact base64 name with expected APC control keys.
    #[test]
    fn prop_shm_transfer_validation_and_encoding(
        image_raw in 1u32..=10_000u32,
        format in arb_pixel_format(),
        width in 1u32..=4096u32,
        height in 1u32..=4096u32,
        leading_slash in any::<bool>(),
        stem in "[a-zA-Z0-9._-]{1,48}",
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
        let image_id = NonZeroU32::new(image_raw)
            .ok_or_else(|| TestCaseError::fail("non-zero image id expected"))?;
        let valid_name = if leading_slash {
            format!("/{stem}")
        } else {
            stem.clone()
        };
        let plan = ShmTransfer::encode(image_id, format, width, height, &valid_name)
            .map_err(|err| TestCaseError::fail(format!("valid shm name rejected: {err}")))?;
        prop_assert_eq!(plan.name, valid_name.clone());
        let expected_b64 = base64::engine::general_purpose::STANDARD.encode(valid_name.as_bytes());
        prop_assert!(plan.sequence.starts_with("\x1b_Ga=t,f="));
        prop_assert!(plan.sequence.contains(&format!("t=s,s={width},v={height},i={image_id};")), "expected match");
        prop_assert!(plan.sequence.ends_with(&format!("{expected_b64}\x1b\\")), "expected match");

        // Nested slash must be rejected.
        let nested = format!("/{stem}/nested");
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, format, width, height, &nested),
            Err(FastpathError::InvalidShmName(_))
        ));
        // Empty and bare slash must be rejected.
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, format, width, height, ""),
            Err(FastpathError::InvalidShmName(_))
        ));
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, format, width, height, "/"),
            Err(FastpathError::InvalidShmName(_))
        ));
    }

    /// `encode_frame` enforces strict positive bounds inside `root_width × root_height`
    /// without integer overflow, and `parse_placeholder_reply` strictly correlates
    /// `query_id`, `OK` status, and capability flags.
    #[test]
    fn prop_fastpath_frame_bounds_and_placeholder_correlation(
        image_raw in 1u32..=10_000u32,
        format in arb_pixel_format(),
        root_w in 1u32..=2048u32,
        root_h in 1u32..=2048u32,
        x in 0u32..=2048u32,
        y in 0u32..=2048u32,
        w in 0u32..=2048u32,
        h in 0u32..=2048u32,
        u_flag in any::<bool>(),
        c_flag in any::<bool>(),
    ) {
        let image_id = NonZeroU32::new(image_raw)
            .ok_or_else(|| TestCaseError::fail("non-zero image id expected"))?;
        let rect = FrameRect { x, y, width: w, height: h };
        let valid = w > 0
            && h > 0
            && x.checked_add(w).is_some_and(|end| end <= root_w)
            && y.checked_add(h).is_some_and(|end| end <= root_h);

        let res = encode_frame(image_id, format, root_w, root_h, rect, "AAAA");
        if valid {
            let seq = res.map_err(|err| TestCaseError::fail(format!("valid rect failed: {err}")))?;
            prop_assert!(seq.contains(&format!("a=f,f=")));
            prop_assert!(seq.contains(&format!(",i={image_id},x={x},y={y},s={w},v={h};AAAA\x1b\\")), "expected match");
        } else {
            prop_assert!(matches!(res, Err(FastpathError::InvalidRect(_))));
        }

        // Verify compose, delete, placement, and virtual placement wire formatting.
        let compose = encode_compose(image_id, 1, x, y);
        prop_assert_eq!(compose, format!("\x1b_Ga=c,i={image_id},r=1,x={x},y={y}\x1b\\"));
        let del = encode_delete(image_id);
        prop_assert!(del.contains(&format!("i={image_id}")), "expected match");
        let place = encode_placement(image_id, Placement::default());
        prop_assert!(place.contains(&format!("i={image_id}")), "expected match");
        let vplace = encode_virtual_placement(image_id, image_id, image_id);
        prop_assert!(vplace.contains(&format!("i={image_id}")), "expected match");

        // Placeholder query & reply correlation.
        let query = encode_placeholder_query(image_id);
        prop_assert_eq!(query, format!("\x1b_Ga=q,i={image_id},e=T,U=1,C=1\x1b\\"));

        let mut parts = vec![format!("i={image_id}"), "e=T".to_owned()];
        if u_flag {
            parts.push("U=1".to_owned());
        }
        if c_flag {
            parts.push("C=1".to_owned());
        }
        let ok_frame = format!("\x1b_G{};OK\x1b\\", parts.join(","));
        prop_assert_eq!(
            parse_placeholder_reply(ok_frame.as_bytes(), image_id),
            Some(PlaceholderSupport {
                unicode_placeholders: u_flag,
                unchanged_cursor: c_flag,
            })
        );
        let err_frame = format!("\x1b_G{};EINVAL\x1b\\", parts.join(","));
        prop_assert_eq!(parse_placeholder_reply(err_frame.as_bytes(), image_id), None);
    }
}
