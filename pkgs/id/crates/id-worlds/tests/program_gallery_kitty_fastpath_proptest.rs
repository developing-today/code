//! Property-based tests for [`id_worlds::program_gallery::SearchIndex`] /
//! [`id_worlds::program_gallery::Gallery`] and [`id_worlds::kitty_fastpath`].
//!
//! Wave 64 audit batch (`Refs #20785`).

use std::num::NonZeroU32;

use ed25519_dalek::SigningKey;
use id_worlds::kitty_fastpath::{
    FastpathError, FrameRect, PixelFormat, PlaceholderSupport, ShmTransfer, encode_compose,
    encode_frame, encode_placeholder_query, encode_virtual_placement, parse_placeholder_reply,
};
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_gallery::{
    Gallery, MAX_QUERY_BYTES, MAX_SEARCH_RESULTS, SearchError, SearchIndex, SearchQuery,
};
use id_worlds::program_registry::{AdmitAll, Registry};
use proptest::prelude::*;

fn arb_pixel_format() -> impl Strategy<Value = PixelFormat> {
    prop_oneof![
        Just(PixelFormat::Png),
        Just(PixelFormat::Rgba),
        Just(PixelFormat::Rgb),
    ]
}

proptest! {
    /// `SearchIndex` and `Gallery` respect `MAX_QUERY_BYTES`, `MAX_SEARCH_RESULTS`,
    /// category filters, exact-name ranking precedence, and removal consistency.
    #[test]
    fn program_gallery_search_ranking_and_bounds(
        seed in any::<u8>(),
        v1 in 1_u64..=500,
        v2 in 501_u64..=1_000,
        limit in 0_usize..=250,
    ) {
        let author = SigningKey::from_bytes(&[seed; 32]);
        let b1 = export(
            b"\0asm\x01\0\0\0alpha-v1".to_vec(),
            ProgramSpec {
                name: "starfield",
                version: v1,
                licence: Some("MIT"),
                description: Some("Interactive visual simulation"),
                categories: &["visual", "demo"],
                http_fetch_sources: &[],
                level: None,
            },
            &author,
        );
        let b2 = export(
            b"\0asm\x01\0\0\0beta-v2".to_vec(),
            ProgramSpec {
                name: "starfield-pro",
                version: v2,
                licence: Some("MIT"),
                description: Some("Extended starfield tool"),
                categories: &["tool"],
                http_fetch_sources: &[],
                level: None,
            },
            &author,
        );
        prop_assert!(b1.is_ok() && b2.is_ok());

        if let (Ok(bundle1), Ok(bundle2)) = (b1, b2) {
            let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
            let r1 = gallery.publish(&bundle1.to_bytes());
            let r2 = gallery.publish(&bundle2.to_bytes());
            prop_assert!(r1.is_ok() && r2.is_ok());

            if let (Ok(rec1), Ok(rec2)) = (r1, r2) {
                let mut index = SearchIndex::rebuild([rec1.clone(), rec2.clone()]);
                prop_assert_eq!(index.len(), 2);
                prop_assert!(!index.is_empty());

                // Exact name match ("starfield") ranks ahead of higher-version "starfield-pro".
                let hits = index.search(&SearchQuery {
                    text: "starfield".to_owned(),
                    category: None,
                    limit: Some(limit),
                });
                prop_assert!(hits.is_ok());
                if let Ok(results) = hits {
                    prop_assert!(results.len() <= limit.min(MAX_SEARCH_RESULTS));
                    if limit >= 2 {
                        prop_assert_eq!(results.len(), 2);
                        prop_assert_eq!(&results[0], &rec1);
                        prop_assert_eq!(&results[1], &rec2);
                    }
                }

                // Category filter isolates matching record.
                let cat_hits = index.search(&SearchQuery {
                    text: String::new(),
                    category: Some("tool".to_owned()),
                    limit: None,
                });
                prop_assert_eq!(cat_hits.ok(), Some(vec![rec2]));

                // Oversized query is refused with QueryTooLong.
                let too_long = "q".repeat(MAX_QUERY_BYTES + 1);
                prop_assert_eq!(
                    index.search(&SearchQuery {
                        text: too_long,
                        category: None,
                        limit: None,
                    }),
                    Err(SearchError::QueryTooLong(MAX_QUERY_BYTES + 1))
                );

                // Removing by content hash shrinks index cleanly.
                let h1 = bundle1.identity().content_hash;
                index.remove(&h1);
                prop_assert_eq!(index.len(), 1);
            }
        }
    }

    /// `ShmTransfer::encode` accepts valid POSIX names (with optional single leading `/`),
    /// emits well-formed `t=s` APC sequences, and rejects empty, oversized, internal-slash,
    /// and control-char names.
    #[test]
    fn kitty_fastpath_shm_transfer_validation_and_framing(
        id_raw in 1_u32..=10_000,
        fmt in arb_pixel_format(),
        width in 1_u32..=4096,
        height in 1_u32..=4096,
        leading_slash in any::<bool>(),
        stem in "[a-zA-Z0-9._-]{1,40}",
    ) {
        let Some(image_id) = NonZeroU32::new(id_raw) else {
            prop_assert!(false, "id_raw >= 1");
            return Ok(());
        };
        let name = if leading_slash {
            format!("/{stem}")
        } else {
            stem.clone()
        };

        let encoded = ShmTransfer::encode(image_id, fmt, width, height, &name);
        prop_assert!(encoded.is_ok());
        if let Ok(transfer) = encoded {
            prop_assert_eq!(transfer.name, name);
            prop_assert!(transfer.sequence.starts_with("\x1b_Ga=t,"));
            prop_assert!(transfer.sequence.contains(",t=s,"));
            prop_assert!(transfer.sequence.ends_with("\x1b\\"));
        }

        // Invalid POSIX names are rejected.
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, fmt, width, height, ""),
            Err(FastpathError::InvalidShmName(_))
        ));
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, fmt, width, height, "/"),
            Err(FastpathError::InvalidShmName(_))
        ));
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, fmt, width, height, &format!("/{stem}/nested")),
            Err(FastpathError::InvalidShmName(_))
        ), "expected ShmTransfer::encode");
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, fmt, width, height, &format!("{stem}\x00")),
            Err(FastpathError::InvalidShmName(_))
        ), "expected ShmTransfer::encode");
        let overlong = "x".repeat(256);
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, fmt, width, height, &overlong),
            Err(FastpathError::InvalidShmName(_))
        ));
    }

    /// `encode_frame` enforces strict `FrameRect` bounds against `(root_width, root_height)`
    /// without integer overflow, and `encode_compose` / `encode_virtual_placement` emit
    /// well-formed APC sequences.
    #[test]
    fn kitty_fastpath_frame_rect_and_compose_invariants(
        id_raw in 1_u32..=10_000,
        fmt in arb_pixel_format(),
        root_w in 1_u32..=1024,
        root_h in 1_u32..=1024,
        x in 0_u32..=1100,
        y in 0_u32..=1100,
        w in 0_u32..=1100,
        h in 0_u32..=1100,
        frame_num in 1_u32..=50,
    ) {
        let Some(image_id) = NonZeroU32::new(id_raw) else {
            prop_assert!(false, "id_raw >= 1");
            return Ok(());
        };
        let rect = FrameRect {
            x,
            y,
            width: w,
            height: h,
        };
        let valid = w > 0
            && h > 0
            && x.checked_add(w).is_some_and(|end| end <= root_w)
            && y.checked_add(h).is_some_and(|end| end <= root_h);

        let res = encode_frame(image_id, fmt, root_w, root_h, rect, "AAAA");
        if valid {
            prop_assert!(res.is_ok());
            if let Ok(seq) = res {
                prop_assert!(seq.starts_with("\x1b_Ga=f,"));
                prop_assert!(seq.ends_with(";AAAA\x1b\\"));
            }
        } else {
            prop_assert!(matches!(res, Err(FastpathError::InvalidRect(_))));
        }

        // Overflowing coordinates near u32::MAX are safely rejected.
        let overflow_rect = FrameRect {
            x: u32::MAX,
            y: 0,
            width: 1,
            height: 1,
        };
        prop_assert!(matches!(
            encode_frame(image_id, fmt, root_w, root_h, overflow_rect, "AAAA"),
            Err(FastpathError::InvalidRect(_))
        ));

        let compose = encode_compose(image_id, frame_num, x, y);
        prop_assert!(compose.starts_with("\x1b_Ga=c,"));
        prop_assert!(compose.ends_with("\x1b\\"));

        if let (Some(cols), Some(rows)) = (NonZeroU32::new(root_w), NonZeroU32::new(root_h)) {
            let vp = encode_virtual_placement(image_id, cols, rows);
            prop_assert!(vp.starts_with("\x1b_Ga=p,U=1,"));
            prop_assert!(vp.ends_with(",q=2\x1b\\"));
        }
    }

    /// `parse_placeholder_reply` correlates `query_id`, parses `U` and `C` flags strictly,
    /// and rejects mismatched IDs, non-OK statuses, duplicate keys, and frames > 128 bytes.
    #[test]
    fn kitty_fastpath_placeholder_reply_parsing(
        id_raw in 1_u32..=100_000,
        u_flag in any::<bool>(),
        c_flag in any::<bool>(),
    ) {
        let Some(qid) = NonZeroU32::new(id_raw) else {
            prop_assert!(false, "id_raw >= 1");
            return Ok(());
        };
        let query = encode_placeholder_query(qid);
        prop_assert!(query.starts_with("\x1b_Ga=q,"));
        prop_assert!(query.ends_with("\x1b\\"));

        let reply = format!(
            "\x1b_Gi={qid},e=T,U={},C={};OK\x1b\\",
            u8::from(u_flag),
            u8::from(c_flag)
        );
        prop_assert_eq!(
            parse_placeholder_reply(reply.as_bytes(), qid),
            Some(PlaceholderSupport {
                unicode_placeholders: u_flag,
                unchanged_cursor: c_flag,
            })
        );

        // Wrong query ID returns None.
        if let Some(other_qid) = NonZeroU32::new(id_raw.saturating_add(1)) {
            if other_qid != qid {
                prop_assert_eq!(parse_placeholder_reply(reply.as_bytes(), other_qid), None);
            }
        }

        // Non-OK status, duplicate key, and >128 byte frame all return None.
        let err_reply = format!("\x1b_Gi={qid},e=T,U=1;EINVAL\x1b\\");
        prop_assert_eq!(parse_placeholder_reply(err_reply.as_bytes(), qid), None);
        let dup_reply = format!("\x1b_Gi={qid},e=T,U=1,U=0;OK\x1b\\");
        prop_assert_eq!(parse_placeholder_reply(dup_reply.as_bytes(), qid), None);
        let oversized = vec![b'a'; 129];
        prop_assert_eq!(parse_placeholder_reply(&oversized, qid), None);
    }
}
