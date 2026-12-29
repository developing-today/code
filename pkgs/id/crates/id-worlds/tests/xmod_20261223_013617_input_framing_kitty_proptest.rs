//! Cross-module property-based integration tests coupling `input_framing`,
//! `kitty_graphics`, `kitty_still`, and `kitty_fastpath` (`Refs #20785`).
//!
//! Run telemetry:
//! - Runtime model: `Gemini` (generic runtime identifier only)
//! - Local timestamp: `2026-12-23T01:36:17-06:00` (`America/Chicago`)
//! - UTC timestamp: `2026-12-23T07:36:17Z`
//! - Seed: `Gemini|2026-12-23T01:36:17-06:00|2026-12-23T07:36:17Z`

use std::borrow::Cow;
use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use base64::Engine as _;
use id_worlds::input_framing::{
    AssemblyError, IncompleteReason, InputAssembler, Limits, ReplyDisposition, ReplyFilter,
};
use id_worlds::kitty_fastpath::{
    FastpathError, FrameRect, PixelFormat, ShmTransfer, encode_compose, encode_frame,
    encode_placeholder_query, encode_virtual_placement, parse_placeholder_reply,
};
use id_worlds::kitty_graphics::{
    Action, GraphicsGate, KittyGraphicsError, PNG_QUERY, PayloadClass, Placement, PngInfo,
    StillPayload, encode_delete, encode_placement, encode_query, encode_still,
};
use id_worlds::kitty_still::{
    CellBudget, FALLBACK_CELL_HEIGHT_PX, FALLBACK_CELL_WIDTH_PX, StillLookupError, StillPrepError,
    StillSource, lookup_still, prepare_still,
};
use proptest::prelude::*;

/// Minimal valid 1x1 PNG extracted from `PNG_QUERY`'s base64 payload.
fn tiny_valid_png() -> Option<Vec<u8>> {
    let body = PNG_QUERY.strip_prefix("\x1b_G")?.strip_suffix("\x1b\\")?;
    let (_, b64) = body.split_once(';')?;
    base64::engine::general_purpose::STANDARD.decode(b64).ok()
}

struct MapStillSource {
    key: blake3::Hash,
    bytes: Vec<u8>,
}

impl StillSource for MapStillSource {
    fn still_asset(&self, content: &blake3::Hash) -> Option<Cow<'_, [u8]>> {
        if *content == self.key {
            Some(Cow::Borrowed(self.bytes.as_slice()))
        } else {
            None
        }
    }
}

struct CsiReplyConsumer;

impl ReplyFilter for CsiReplyConsumer {
    fn classify(&mut self, token: &[u8]) -> ReplyDisposition {
        if token.starts_with(b"\x1b[") {
            ReplyDisposition::Consume
        } else {
            ReplyDisposition::Forward
        }
    }
}

fn payload_class_strategy() -> impl Strategy<Value = PayloadClass> {
    prop_oneof![
        Just(PayloadClass::Png),
        Just(PayloadClass::Rgba),
        Just(PayloadClass::RgbaZlib),
    ]
}

fn pixel_format_strategy() -> impl Strategy<Value = PixelFormat> {
    prop_oneof![
        Just(PixelFormat::Png),
        Just(PixelFormat::Rgba),
        Just(PixelFormat::Rgb),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `GraphicsGate` enforces probe gating, query/reply correlation, re-query reset,
    /// and strict RGBA payload sizing across `PayloadClass::ALL`.
    #[test]
    fn graphics_gate_query_observe_reply_and_encode_still_invariants(
        kitty_enabled in any::<bool>(),
        class in payload_class_strategy(),
        reply_ok in any::<bool>(),
        id_raw in 1u32..=10_000,
        width in 1u32..=16,
        height in 1u32..=16,
        compress in any::<bool>(),
    ) {
        let Some(image_id) = NonZeroU32::new(id_raw) else {
            return Err(TestCaseError::fail("id_raw is >= 1"));
        };
        let mut gate = GraphicsGate::new(kitty_enabled);

        // Unsolicited replies must never be consumed or open any class.
        let unsolicited = format!("Gi={};OK", class.query_id());
        prop_assert!(!gate.observe_reply(unsolicited.as_bytes()));
        prop_assert!(!gate.accepts(class));

        let query = gate.query(class);
        if !kitty_enabled {
            prop_assert!(query.is_none());
            prop_assert!(!gate.accepts(class));
            let rgba = vec![0u8; (width * height * 4) as usize];
            let payload = StillPayload::Rgba {
                data: &rgba,
                width,
                height,
                compress,
            };
            let gated = gate.encode_still(image_id, payload, Action::Store);
            prop_assert_eq!(gated, Ok(None));
        } else {
            prop_assert_eq!(query.as_deref(), Some(encode_query(class)));
            let reply_body = if reply_ok {
                format!("Gi={};OK", class.query_id())
            } else {
                format!("Gi={};EINVAL:unsupported", class.query_id())
            };
            prop_assert!(gate.observe_reply(reply_body.as_bytes()));
            prop_assert_eq!(gate.accepts(class), reply_ok);

            // Second identical reply after completion must not be consumed.
            prop_assert!(!gate.observe_reply(reply_body.as_bytes()));

            // Re-querying closes the class until answered again.
            prop_assert!(gate.query(class).is_some());
            prop_assert!(!gate.accepts(class));
        }

        // Direct RGBA encoding validates exact byte length and emits bounded APC sequences.
        let expected_len = (width as usize) * (height as usize) * 4;
        let rgba = vec![0x7fu8; expected_len];
        let payload = StillPayload::Rgba {
            data: &rgba,
            width,
            height,
            compress,
        };
        let encoded = encode_still(image_id, payload, Action::Store);
        prop_assert!(encoded.is_ok());
        if let Ok(seq) = encoded {
            prop_assert!(seq.starts_with("\x1b_G"));
            prop_assert!(seq.ends_with("\x1b\\"));
            let needle = format!("i={image_id}");
            prop_assert!(seq.contains(&needle));
            prop_assert!(seq.contains("f=32"));
            prop_assert_eq!(seq.contains("o=z"), compress);
        }

        // Truncating by one byte must fail with SizeMismatch.
        let bad_payload = StillPayload::Rgba {
            data: &rgba[..expected_len.saturating_sub(1)],
            width,
            height,
            compress,
        };
        let bad_res = encode_still(image_id, bad_payload, Action::Store);
        prop_assert_eq!(
            bad_res,
            Err(KittyGraphicsError::SizeMismatch {
                expected: expected_len as u64,
                actual: (expected_len.saturating_sub(1)) as u64,
            })
        );
    }

    /// `lookup_still` -> `prepare_still` -> `GraphicsGate::encode_still` ->
    /// `encode_placement` / `encode_delete` preserves content-hash verification,
    /// cell-budget bounds, and PNG passthrough.
    #[test]
    fn still_lookup_prepare_and_gate_pipeline(
        columns in 0u16..=80,
        rows in 0u16..=40,
        cell_w in 0u16..=24,
        cell_h in 0u16..=48,
        use_cell_px in any::<bool>(),
        id_raw in 1u32..=10_000,
    ) {
        let Some(png_bytes) = tiny_valid_png() else {
            return Err(TestCaseError::fail("canonical PNG_QUERY must decode"));
        };
        let Some(image_id) = NonZeroU32::new(id_raw) else {
            return Err(TestCaseError::fail("id_raw is >= 1"));
        };
        let info = PngInfo::parse(&png_bytes);
        prop_assert_eq!(info, Ok(PngInfo { width: 1, height: 1 }));

        let hash = blake3::hash(&png_bytes);
        let source = MapStillSource {
            key: hash,
            bytes: png_bytes.clone(),
        };
        let fetched = lookup_still(&source, &hash);
        prop_assert!(fetched.is_ok());

        // Missing hash fails with Missing.
        let other_hash = blake3::hash(b"missing-still-asset");
        if other_hash != hash {
            prop_assert_eq!(
                lookup_still(&source, &other_hash),
                Err(StillLookupError::Missing(other_hash))
            );
        }

        // Tampered bytes under the requested key fail with HashMismatch.
        let mut tampered = png_bytes.clone();
        if let Some(last) = tampered.last_mut() {
            *last ^= 0xff;
        }
        let tampered_source = MapStillSource {
            key: hash,
            bytes: tampered.clone(),
        };
        let tampered_actual = blake3::hash(&tampered);
        prop_assert_eq!(
            lookup_still(&tampered_source, &hash),
            Err(StillLookupError::HashMismatch {
                expected: hash,
                actual: tampered_actual,
            })
        );

        let budget = CellBudget {
            columns,
            rows,
            cell_px: if use_cell_px {
                Some((cell_w, cell_h))
            } else {
                None
            },
        };
        let expected_cell = if use_cell_px && cell_w > 0 && cell_h > 0 {
            (u32::from(cell_w), u32::from(cell_h))
        } else {
            (
                u32::from(FALLBACK_CELL_WIDTH_PX),
                u32::from(FALLBACK_CELL_HEIGHT_PX),
            )
        };
        prop_assert_eq!(budget.cell_size(), expected_cell);

        // Closed gate short-circuits to Ok(None) before inspecting budget or asset.
        let closed_gate = GraphicsGate::new(false);
        prop_assert_eq!(prepare_still(&png_bytes, budget, &closed_gate), Ok(None));

        // Open PNG gate prepares or rejects empty budget cleanly.
        let mut open_gate = GraphicsGate::new(true);
        open_gate.record_answer(PayloadClass::Png, true);
        let prepared = prepare_still(&png_bytes, budget, &open_gate);
        if columns == 0 || rows == 0 {
            prop_assert_eq!(prepared, Err(StillPrepError::EmptyBudget));
        } else {
            prop_assert!(prepared.is_ok());
            if let Ok(Some(still)) = prepared {
                prop_assert!(still.is_passthrough());
                prop_assert_eq!(still.width(), 1);
                prop_assert_eq!(still.height(), 1);
                prop_assert!(still.columns() >= 1 && still.columns() <= columns);
                prop_assert!(still.rows() >= 1 && still.rows() <= rows);

                let placement: Placement = still.placement();
                let encoded = open_gate.encode_still(
                    image_id,
                    still.payload(),
                    Action::Place(placement),
                );
                prop_assert!(matches!(encoded, Ok(Some(ref s)) if s.starts_with("\x1b_G") && s.ends_with("\x1b\\")));

                let place_seq = encode_placement(image_id, placement);
                prop_assert!(place_seq.starts_with("\x1b_Ga=p,"));
                prop_assert!(place_seq.ends_with(",q=2\x1b\\"));

                let del_seq = encode_delete(image_id);
                prop_assert_eq!(del_seq, format!("\x1b_Ga=d,d=I,i={image_id},q=2\x1b\\"));
            } else {
                prop_assert!(false, "open PNG gate with non-empty budget must return Some");
            }
        }
    }

    /// `InputAssembler` produces identical token streams across arbitrary chunk
    /// splits, preserves forwarded key order under `ReplyFilter`, and enforces
    /// token-length and incomplete-deadline limits.
    #[test]
    fn input_assembler_chunk_invariance_and_reply_filter(
        items in prop::collection::vec(
            prop_oneof![
                prop::char::range('a', 'z').prop_map(|c| c.to_string().into_bytes()),
                Just("é".as_bytes().to_vec()),
                (1u8..=99u8).prop_map(|n| format!("\x1b[{n}R").into_bytes()),
            ],
            1..20,
        ),
        split_points in prop::collection::vec(0usize..=128, 1..12),
    ) {
        let mut wire = Vec::new();
        let mut expected_all = Vec::new();
        let mut expected_keys = Vec::new();
        for tok in &items {
            wire.extend_from_slice(tok);
            expected_all.push(tok.clone());
            if !tok.starts_with(b"\x1b[") {
                expected_keys.push(tok.clone());
            }
        }

        let now = Instant::now();
        // Single-shot assembly
        let mut single = InputAssembler::default();
        let single_out = single.push(&wire, now);
        prop_assert_eq!(single_out, Ok(expected_all.clone()));
        prop_assert!(single.is_empty());
        prop_assert_eq!(single.finish(), Ok(()));

        // Chunked assembly across arbitrary cut points
        let mut cuts = split_points;
        cuts.retain(|&p| p <= wire.len());
        cuts.sort_unstable();
        cuts.dedup();

        let mut chunked = InputAssembler::default();
        let mut chunked_out = Vec::new();
        let mut prev = 0usize;
        for cut in cuts {
            let out = chunked.push(&wire[prev..cut], now);
            prop_assert!(out.is_ok());
            if let Ok(mut batch) = out {
                chunked_out.append(&mut batch);
            }
            prev = cut;
        }
        let tail = chunked.push(&wire[prev..], now);
        prop_assert!(tail.is_ok());
        if let Ok(mut batch) = tail {
            chunked_out.append(&mut batch);
        }
        prop_assert_eq!(chunked_out, expected_all);
        prop_assert_eq!(chunked.finish(), Ok(()));

        // ReplyFilter drops CSI replies while preserving exact key order
        let mut filtered = InputAssembler::default();
        let mut consumer = CsiReplyConsumer;
        let kept = filtered.push_filtered(&wire, now, &mut consumer);
        prop_assert_eq!(kept, Ok(expected_keys));

        // Deadline enforcement on an incomplete CSI token
        let mut deadline_asm = InputAssembler::new(Limits::new(64, Duration::from_secs(2)));
        let partial = deadline_asm.push(b"\x1b[12", now);
        prop_assert_eq!(partial, Ok(Vec::new()));
        prop_assert_eq!(deadline_asm.pending_len(), 4);
        let expired = deadline_asm.check_deadline(now + Duration::from_secs(3));
        prop_assert_eq!(
            expired,
            Err(AssemblyError::IncompleteToken {
                token: b"\x1b[12".to_vec(),
                reason: IncompleteReason::Deadline,
            })
        );
    }

    /// `kitty_fastpath` SHM naming, frame-rectangle bounds, and placeholder reply
    /// correlation uphold protocol framing invariants.
    #[test]
    fn kitty_fastpath_shm_frame_and_placeholder_roundtrip(
        id_raw in 1u32..=10_000,
        other_id_raw in 1u32..=10_000,
        format in pixel_format_strategy(),
        root_w in 1u32..=2048,
        root_h in 1u32..=2048,
        x_frac in 0u32..=100,
        y_frac in 0u32..=100,
        unicode_flag in any::<bool>(),
        cursor_flag in any::<bool>(),
        shm_suffix in "[a-zA-Z0-9._-]{1,32}",
    ) {
        let Some(image_id) = NonZeroU32::new(id_raw) else {
            return Err(TestCaseError::fail("id_raw is >= 1"));
        };
        let Some(other_id) = NonZeroU32::new(other_id_raw) else {
            return Err(TestCaseError::fail("other_id_raw is >= 1"));
        };

        // Valid POSIX SHM name with leading slash encodes cleanly.
        let valid_name = format!("/idw-{shm_suffix}");
        let shm = ShmTransfer::encode(image_id, format, root_w, root_h, &valid_name);
        prop_assert!(shm.is_ok());
        if let Ok(plan) = shm {
            prop_assert_eq!(plan.name, valid_name);
            prop_assert!(plan.sequence.starts_with("\x1b_Ga=t,"));
            prop_assert!(plan.sequence.contains("t=s"));
            prop_assert!(plan.sequence.ends_with("\x1b\\"));
        }

        // Interior slash must be rejected.
        let bad_name = format!("/bad/{shm_suffix}");
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, format, root_w, root_h, &bad_name),
            Err(FastpathError::InvalidShmName(_))
        ));

        // In-bounds frame rectangle succeeds; zero-width rectangle fails.
        let x = (root_w.saturating_sub(1)).min(x_frac % root_w);
        let y = (root_h.saturating_sub(1)).min(y_frac % root_h);
        let w = (root_w - x).max(1);
        let h = (root_h - y).max(1);
        let rect = FrameRect {
            x,
            y,
            width: w,
            height: h,
        };
        let frame_seq = encode_frame(image_id, format, root_w, root_h, rect, "AAAA");
        prop_assert!(matches!(frame_seq, Ok(ref s) if s.starts_with("\x1b_Ga=f,") && s.ends_with("\x1b\\")));

        let zero_rect = FrameRect {
            x: 0,
            y: 0,
            width: 0,
            height: 1,
        };
        prop_assert!(matches!(
            encode_frame(image_id, format, root_w, root_h, zero_rect, "AAAA"),
            Err(FastpathError::InvalidRect(_))
        ));

        let compose = encode_compose(image_id, 1, x, y);
        prop_assert!(compose.starts_with("\x1b_Ga=c,") && compose.ends_with("\x1b\\"));

        // Placeholder query + reply correlation
        let query_seq = encode_placeholder_query(image_id);
        let query_needle = format!("i={image_id},e=T,U=1,C=1");
        prop_assert!(query_seq.contains(&query_needle));

        let u_bit = u8::from(unicode_flag);
        let c_bit = u8::from(cursor_flag);
        let reply = format!("\x1b_Gi={image_id},e=T,U={u_bit},C={c_bit};OK\x1b\\");
        let parsed = parse_placeholder_reply(reply.as_bytes(), image_id);
        prop_assert!(parsed.is_some());
        if let Some(sup) = parsed {
            prop_assert_eq!(sup.unicode_placeholders, unicode_flag);
            prop_assert_eq!(sup.unchanged_cursor, cursor_flag);
        }

        if other_id != image_id {
            prop_assert!(parse_placeholder_reply(reply.as_bytes(), other_id).is_none());
        }

        let Some(cols_nz) = NonZeroU32::new(10) else {
            return Err(TestCaseError::fail("10 is non-zero"));
        };
        let Some(rows_nz) = NonZeroU32::new(5) else {
            return Err(TestCaseError::fail("5 is non-zero"));
        };
        let vplace = encode_virtual_placement(image_id, cols_nz, rows_nz);
        prop_assert_eq!(
            vplace,
            format!("\x1b_Ga=p,U=1,i={image_id},c=10,r=5,q=2\x1b\\")
        );
    }
}
