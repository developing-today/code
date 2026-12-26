//! Property-based tests for [`id_worlds::input_framing`] and
//! [`id_worlds::program_bundle`].
//!
//! Wave 65 audit batch (`Refs #20785`).

use std::time::{Duration, Instant};

use ed25519_dalek::SigningKey;
use id_worlds::input_framing::{
    AssemblyError, IncompleteReason, InputAssembler, Limits, ReplyDisposition, ReplyFilter,
};
use id_worlds::program_bundle::{
    ProgramBundle, ProgramSpec, Viewer, export, is_portable_category,
};
use proptest::prelude::*;

struct ConsumeCsi;

impl ReplyFilter for ConsumeCsi {
    fn classify(&mut self, token: &[u8]) -> ReplyDisposition {
        if token.starts_with(b"\x1b[") {
            ReplyDisposition::Consume
        } else {
            ReplyDisposition::Forward
        }
    }
}

fn arb_viewer() -> impl Strategy<Value = Viewer> {
    prop_oneof![
        any::<u64>().prop_map(|pid| Viewer::Seat { pid }),
        (any::<u64>(), "[a-z0-9_-]{1,16}").prop_map(|(pid, role)| Viewer::Role { pid, role }),
        Just(Viewer::Spectator),
        Just(Viewer::PublicArchive),
    ]
}

proptest! {
    /// `InputAssembler` is invariant to arbitrary chunk splitting across valid ASCII/UTF-8
    /// and CSI escape sequences, and `push_filtered` drops only consumed tokens in order.
    #[test]
    fn input_assembler_chunk_invariance_and_filtering(
        text in "[a-zA-Z0-9]{1,24}",
        csi_param in 1_u8..=99,
        split_at in 0_usize..=40,
    ) {
        let now = Instant::now();
        let mut stream = Vec::new();
        stream.extend_from_slice(text.as_bytes());
        stream.extend_from_slice(format!("\x1b[{csi_param}A").as_bytes());

        // Feed whole stream at once.
        let mut whole = InputAssembler::new(Limits::default());
        let whole_tokens = whole.push(&stream, now);
        prop_assert!(whole_tokens.is_ok());
        prop_assert_eq!(whole.finish(), Ok(()));

        // Feed split at an arbitrary byte boundary.
        let idx = split_at.min(stream.len());
        let mut chunked = InputAssembler::new(Limits::default());
        let p1 = chunked.push(&stream[..idx], now);
        let p2 = chunked.push(&stream[idx..], now);
        prop_assert!(p1.is_ok() && p2.is_ok());
        prop_assert_eq!(chunked.finish(), Ok(()));

        if let (Ok(wt), Ok(mut c1), Ok(c2)) = (whole_tokens, p1, p2) {
            c1.extend(c2);
            prop_assert_eq!(c1, wt);
        }

        // push_filtered removes the CSI token while preserving all ASCII tokens in order.
        let mut filtered = InputAssembler::new(Limits::default());
        let mut filter = ConsumeCsi;
        let kept = filtered.push_filtered(&stream, now, &mut filter);
        prop_assert!(kept.is_ok());
        if let Ok(tokens) = kept {
            let expected: Vec<Vec<u8>> = text.as_bytes().iter().map(|&b| vec![b]).collect();
            prop_assert_eq!(tokens, expected);
        }
    }

    /// `InputAssembler` enforces `IncompleteReason::Eof`, `IncompleteReason::Deadline`,
    /// `TokenTooLong`, and `QueueLoss`.
    #[test]
    fn input_assembler_error_modes(
        deadline_ms in 10_u64..=500,
        max_len in 2_usize..=16,
    ) {
        let t0 = Instant::now();
        let limits = Limits::new(max_len, Duration::from_millis(deadline_ms));

        // Incomplete ESC sequence at EOF returns IncompleteToken(Eof).
        let mut a = InputAssembler::new(limits);
        prop_assert_eq!(a.push(b"\x1b[1", t0), Ok(Vec::new()));
        prop_assert_eq!(a.pending_len(), 3);
        prop_assert!(!a.is_empty());
        prop_assert_eq!(
            a.finish(),
            Err(AssemblyError::IncompleteToken {
                token: b"\x1b[1".to_vec(),
                reason: IncompleteReason::Eof,
            })
        );

        // Pending token past deadline returns IncompleteToken(Deadline).
        let mut b = InputAssembler::new(limits);
        prop_assert_eq!(b.push(b"\x1b[", t0), Ok(Vec::new()));
        let t_late = t0 + Duration::from_millis(deadline_ms);
        prop_assert_eq!(
            b.check_deadline(t_late),
            Err(AssemblyError::IncompleteToken {
                token: b"\x1b[".to_vec(),
                reason: IncompleteReason::Deadline,
            })
        );

        // Overlong pending CSI parameter triggers TokenTooLong.
        let mut c = InputAssembler::new(limits);
        let mut overlong = vec![0x1b, b'['];
        overlong.extend(std::iter::repeat_n(b'1', max_len));
        prop_assert_eq!(
            c.push(&overlong, t0),
            Err(AssemblyError::TokenTooLong { limit: max_len })
        );

        // queue_lost clears pending state and returns QueueLoss.
        let mut d = InputAssembler::new(limits);
        let _ = d.push(b"\x1b", t0);
        prop_assert_eq!(d.queue_lost(), AssemblyError::QueueLoss);
        prop_assert!(d.is_empty());
    }

    /// `ProgramBundle` export -> `to_bytes` -> `decode` round-trips payload, identity,
    /// and verifiable `BundleRecord`, and rejects tampered payload bytes.
    #[test]
    fn program_bundle_export_decode_and_tamper_invariants(
        seed in any::<u8>(),
        name in "[a-z][a-z0-9-]{1,15}",
        version in 1_u64..=10_000,
        body in prop::collection::vec(any::<u8>(), 1..64),
        cat in "[a-z][a-z0-9-]{1,12}",
    ) {
        prop_assert!(is_portable_category(&cat));
        prop_assert!(!is_portable_category(""));
        prop_assert!(!is_portable_category("UPPER"));

        let mut wasm = b"\0asm\x01\0\0\0".to_vec();
        wasm.extend_from_slice(&body);
        let author = SigningKey::from_bytes(&[seed; 32]);

        let exported = export(
            wasm.clone(),
            ProgramSpec {
                name: &name,
                version,
                licence: Some("MIT"),
                description: Some("Proptest bundle"),
                categories: &[cat.as_str()],
                http_fetch_sources: &[],
                level: None,
            },
            &author,
        );
        prop_assert!(exported.is_ok());

        if let Ok(bundle) = exported {
            let bytes = bundle.to_bytes();
            let decoded = ProgramBundle::decode(&bytes);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtripped) = decoded {
                prop_assert_eq!(roundtripped.payload(), wasm.as_slice());
                prop_assert_eq!(roundtripped.identity(), bundle.identity());
                let rec = roundtripped.record();
                prop_assert!(rec.describes(&roundtripped));
                prop_assert!(rec.verify().is_ok());
            }

            // Flipping the last payload byte invalidates decode verification.
            let mut tampered = bytes;
            if let Some(last) = tampered.last_mut() {
                *last ^= 0xFF;
            }
            prop_assert!(ProgramBundle::decode(&tampered).is_err());
        }
    }

    /// `Viewer` custom `Deserialize` round-trips all variants and rejects unknown fields
    /// even on unit variants (`spectator`, `public_archive`).
    #[test]
    fn program_bundle_viewer_serde_roundtrip_and_unknown_field_rejection(
        viewer in arb_viewer(),
    ) {
        let encoded = serde_json::to_string(&viewer);
        prop_assert!(encoded.is_ok());
        if let Ok(js) = encoded {
            let decoded: Result<Viewer, _> = serde_json::from_str(&js);
            prop_assert_eq!(decoded.ok(), Some(viewer));
        }

        // Unknown field on unit variant must fail custom Deserialize.
        let bad_unit: Result<Viewer, _> =
            serde_json::from_str(r#"{"kind":"spectator","extra":1}"#);
        prop_assert!(bad_unit.is_err());
    }
}
