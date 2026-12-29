//! Cross-module property-based tests for `input_framing`, `shell_contract`,
//! and `shell_listing` (run 20261223-133354, Refs #20785).

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use ed25519_dalek::SigningKey;
use id_worlds::input_framing::{
    AssemblyError, IncompleteReason, InputAssembler, Limits, ReplyDisposition, ReplyFilter,
};
use id_worlds::shell_contract::{Phase, SHELL_CONTRACT_VERSION, ShellContract};
use id_worlds::shell_listing::{
    CONFORMANCE_REPORT_EVIDENCE, ListingArtifact, ListingContractPin, ListingError,
    ListingEvidence, ListingSource, ListingStatement, SHELL_LISTING_PROFILE,
    SHELL_LISTING_PROFILE_VERSION, ShellListing, publish_listing, read_listing,
};
use proptest::prelude::*;

struct DropCsiFilter;

impl ReplyFilter for DropCsiFilter {
    fn classify(&mut self, token: &[u8]) -> ReplyDisposition {
        if token.len() >= 2 && token[0] == 0x1b && token[1] == b'[' {
            ReplyDisposition::Consume
        } else {
            ReplyDisposition::Forward
        }
    }
}

fn valid_token_strategy() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        // Single printable ASCII
        (0x20_u8..=0x7e).prop_map(|b| vec![b]),
        // Multi-byte UTF-8 scalar
        prop::char::ranges(std::borrow::Cow::Borrowed(&[
            '\u{00a0}'..='\u{07ff}',
            '\u{2000}'..='\u{26ff}'
        ]))
        .prop_map(|ch| {
            let mut buf = [0_u8; 4];
            ch.encode_utf8(&mut buf).as_bytes().to_vec()
        }),
        // CSI sequence: ESC [ <0..4 param bytes in 0x30..=0x3f> <final in 0x40..=0x7e>
        (prop::collection::vec(0x30_u8..=0x3f, 0..4), 0x40_u8..=0x7e).prop_map(|(params, fin)| {
            let mut seq = Vec::with_capacity(params.len() + 3);
            seq.push(0x1b);
            seq.push(b'[');
            seq.extend_from_slice(&params);
            seq.push(fin);
            seq
        }),
        // SS3 sequence: ESC O <final in 0x40..=0x7e>
        (0x40_u8..=0x7e).prop_map(|fin| vec![0x1b, b'O', fin]),
    ]
}

proptest! {
    #[test]
    fn input_assembler_chunk_invariance_and_filter_order(
        tokens in prop::collection::vec(valid_token_strategy(), 0..24),
        chunk_sizes in prop::collection::vec(1_usize..7, 1..32),
    ) {
        let stream: Vec<u8> = tokens.iter().flat_map(|t| t.iter().copied()).collect();
        let now = Instant::now();

        let mut assembler = InputAssembler::default();
        let mut emitted = Vec::new();
        let mut offset = 0_usize;
        let mut idx = 0_usize;
        while offset < stream.len() {
            let step = chunk_sizes[idx % chunk_sizes.len()];
            let end = (offset + step).min(stream.len());
            let mut batch = assembler
                .push(&stream[offset..end], now)
                .map_err(|e| TestCaseError::fail(format!("push failed: {e}")))?;
            emitted.append(&mut batch);
            offset = end;
            idx += 1;
        }
        assembler
            .finish()
            .map_err(|e| TestCaseError::fail(format!("finish failed: {e}")))?;
        prop_assert!(assembler.is_empty());
        prop_assert_eq!(assembler.pending_len(), 0);
        prop_assert_eq!(&emitted, &tokens);

        let mut filtered_assembler = InputAssembler::default();
        let mut filter = DropCsiFilter;
        let filtered = filtered_assembler
            .push_filtered(&stream, now, &mut filter)
            .map_err(|e| TestCaseError::fail(format!("push_filtered failed: {e}")))?;
        let expected_filtered: Vec<Vec<u8>> = tokens
            .into_iter()
            .filter(|t| !(t.len() >= 2 && t[0] == 0x1b && t[1] == b'['))
            .collect();
        prop_assert_eq!(filtered, expected_filtered);
    }

    #[test]
    fn input_assembler_bounds_deadlines_and_fatal_error_guards(
        max_len in 2_usize..=12,
        deadline_ms in 10_u64..=500,
    ) {
        let now = Instant::now();
        let limits = Limits::new(max_len, Duration::from_millis(deadline_ms));

        // TokenTooLong when CSI exceeds max_len
        let mut over = InputAssembler::new(limits);
        let mut long_csi = vec![0x1b, b'['];
        long_csi.extend(std::iter::repeat_n(b'1', max_len));
        long_csi.push(b'A');
        prop_assert!(matches!(
            over.push(&long_csi, now),
            Err(AssemblyError::TokenTooLong { limit }) if limit == max_len
        ), "assertion failed");

        // IncompleteToken at EOF
        let mut eof_asm = InputAssembler::new(limits);
        let batch = eof_asm
            .push(&[0x1b, b'['], now)
            .map_err(|e| TestCaseError::fail(format!("partial push failed: {e}")))?;
        prop_assert!(batch.is_empty());
        prop_assert_eq!(eof_asm.pending_len(), 2);
        prop_assert!(matches!(
            eof_asm.finish(),
            Err(AssemblyError::IncompleteToken {
                reason: IncompleteReason::Eof,
                ..
            })
        ), "assertion failed");

        // IncompleteToken at Deadline
        let mut dl_asm = InputAssembler::new(limits);
        let _ = dl_asm
            .push(&[0x1b, b'['], now)
            .map_err(|e| TestCaseError::fail(format!("partial push failed: {e}")))?;
        prop_assert!(matches!(
            dl_asm.check_deadline(now + Duration::from_millis(deadline_ms)),
            Err(AssemblyError::IncompleteToken {
                reason: IncompleteReason::Deadline,
                ..
            })
        ), "assertion failed");

        // MalformedEscape on ESC ESC
        let mut esc_asm = InputAssembler::default();
        prop_assert!(matches!(
            esc_asm.push(&[0x1b, 0x1b], now),
            Err(AssemblyError::MalformedEscape { .. })
        ), "assertion failed");

        // InvalidUtf8 on bad continuation byte
        let mut utf8_asm = InputAssembler::default();
        prop_assert!(matches!(
            utf8_asm.push(&[0xc2, 0x20], now),
            Err(AssemblyError::InvalidUtf8 { .. })
        ), "assertion failed");

        // QueueLoss clears pending buffer
        let mut loss_asm = InputAssembler::default();
        let _ = loss_asm.push(&[0x1b], now);
        prop_assert_eq!(loss_asm.queue_lost(), AssemblyError::QueueLoss);
        prop_assert!(loss_asm.is_empty());
    }

    #[test]
    fn shell_contract_embedded_validation_and_shell_listing_round_trip(
        name in "[a-z][a-z0-9-]{2,12}",
        version_str in "[0-9]{1,2}\\.[0-9]{1,2}\\.[0-9]{1,2}",
        bundle_ver in 1_u64..100,
        hex_byte in any::<u8>(),
        key_byte in 1_u8..250,
        unknown_type in "zz_unknown_[a-z]{3,8}",
    ) {
        let contract = ShellContract::embedded()
            .map_err(|e| TestCaseError::fail(format!("embedded contract failed: {e}")))?;
        prop_assert_eq!(contract.version, SHELL_CONTRACT_VERSION);
        prop_assert!(!contract.client_frames.is_empty());
        prop_assert!(!contract.server_frames.is_empty());

        let bad_client = serde_json::json!({"type": unknown_type});
        prop_assert!(contract.check_client_frame(&bad_client, Phase::Opening).is_err());
        prop_assert!(contract.check_server_frame(&bad_client).is_err());
        prop_assert!(contract.check_client_frame(&serde_json::json!(42), Phase::Opening).is_err());

        let digest = format!("blake3:{}", format!("{hex_byte:02x}").repeat(32));
        let listing = ShellListing {
            profile: SHELL_LISTING_PROFILE.to_owned(),
            profile_version: SHELL_LISTING_PROFILE_VERSION,
            requires: Vec::new(),
            artifact: ListingArtifact {
                name: name.clone(),
                version: version_str,
                digest: digest.clone(),
            },
            source: ListingSource {
                location: format!("https://example.invalid/{name}"),
                license: "MIT".to_owned(),
            },
            targets: vec!["x86_64-unknown-linux-gnu".to_owned()],
            contract: ListingContractPin {
                version: contract.version,
                revision: contract.revision,
                digest: digest.clone(),
            },
            statement: ListingStatement {
                sends: BTreeSet::from(["join".to_owned()]),
                presents: BTreeSet::from(["welcome".to_owned()]),
                providers: Vec::new(),
                workflow: vec!["join".to_owned()],
            },
            exclusions: Vec::new(),
            evidence: vec![ListingEvidence {
                kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
                digest,
            }],
            extensions: BTreeMap::new(),
        };

        let raw_bytes = listing
            .to_bytes()
            .map_err(|e| TestCaseError::fail(format!("listing to_bytes failed: {e}")))?;
        let parsed = ShellListing::parse(&raw_bytes)
            .map_err(|e| TestCaseError::fail(format!("listing parse failed: {e}")))?;
        prop_assert_eq!(&parsed, &listing);

        let key = SigningKey::from_bytes(&[key_byte; 32]);
        let bundle = publish_listing(&listing, bundle_ver, &key)
            .map_err(|e| TestCaseError::fail(format!("publish_listing failed: {e}")))?;
        let encoded = bundle.to_bytes();
        let signed = read_listing(&encoded)
            .map_err(|e| TestCaseError::fail(format!("read_listing failed: {e}")))?;
        prop_assert_eq!(signed.version, bundle_ver);
        prop_assert_eq!(signed.listing, listing);

        let mut bad_listing = parsed;
        bad_listing.evidence.clear();
        let bad_bytes = bad_listing
            .to_bytes()
            .map_err(|e| TestCaseError::fail(format!("bad_listing to_bytes failed: {e}")))?;
        prop_assert!(matches!(
            ShellListing::parse(&bad_bytes),
            Err(ListingError::Malformed(_))
        ));
    }
}
