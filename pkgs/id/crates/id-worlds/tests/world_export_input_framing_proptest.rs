#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based and invariant tests for `world_export` and `input_framing`.
//!
//! Audited modules:
//! - `pkgs/id/crates/id-worlds/src/world_export.rs`
//! - `pkgs/id/crates/id-worlds/src/input_framing.rs`

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use id_worlds::input_framing::{
    AssemblyError, IncompleteReason, InputAssembler, Limits, MAX_TOKEN_BYTES, ReplyDisposition,
    ReplyFilter,
};
use id_worlds::world_export::{
    CustodySet, EXPORT_FORMAT, ExportManifest, ExportSetKind, check_set_chain, prune_export_sets,
};
use proptest::prelude::*;

struct PrefixConsumeFilter {
    prefix: Vec<u8>,
}

impl ReplyFilter for PrefixConsumeFilter {
    fn classify(&mut self, token: &[u8]) -> ReplyDisposition {
        if token.starts_with(&self.prefix) {
            ReplyDisposition::Consume
        } else {
            ReplyDisposition::Forward
        }
    }
}

proptest! {
    #[test]
    fn prune_export_sets_never_deletes_live_chain_or_malformed_sets(
        snap_entries in proptest::collection::btree_set(1u64..10_000u64, 1..6),
        inc_pairs in proptest::collection::vec((0u64..10_000u64, 0u64..10_000u64), 0..8),
        keep_snapshots in 0usize..8,
    ) {
        let mut sets = Vec::new();
        for (i, &entries) in snap_entries.iter().enumerate() {
            sets.push(CustodySet {
                name: format!("snap-{i:02}.exp"),
                set_kind: ExportSetKind::Snapshot,
                base_ordinal: 0,
                entries,
            });
        }
        let mut malformed_names = BTreeSet::new();
        for (i, (base, entries)) in inc_pairs.into_iter().enumerate() {
            let name = format!("inc-{i:02}.exp");
            if entries < base {
                malformed_names.insert(name.clone());
            }
            sets.push(CustodySet {
                name,
                set_kind: ExportSetKind::Incremental,
                base_ordinal: base,
                entries,
            });
        }

        let deletable = prune_export_sets(&sets, keep_snapshots);
        // Output is always sorted.
        let mut sorted = deletable.clone();
        sorted.sort();
        prop_assert_eq!(&deletable, &sorted);

        let del_set: BTreeSet<&str> = deletable.iter().map(String::as_str).collect();
        // Malformed entries (entries < base_ordinal) are never auto-deleted.
        for bad in &malformed_names {
            prop_assert!(!del_set.contains(bad.as_str()));
        }

        // The newest snapshot (and every valid set extending beyond it) is never deleted.
        if let Some(&max_snap) = snap_entries.iter().next_back() {
            for s in &sets {
                if s.set_kind == ExportSetKind::Snapshot && s.base_ordinal == 0 && s.entries == max_snap {
                    prop_assert!(!del_set.contains(s.name.as_str()));
                }
                if s.entries >= s.base_ordinal && s.entries > max_snap {
                    prop_assert!(!del_set.contains(s.name.as_str()));
                }
            }
        }
    }

    #[test]
    fn prune_export_sets_without_snapshots_deletes_nothing(
        inc_pairs in proptest::collection::vec((0u64..500u64, 0u64..500u64), 0..10),
        keep_snapshots in 0usize..5,
    ) {
        let sets: Vec<CustodySet> = inc_pairs
            .into_iter()
            .enumerate()
            .map(|(i, (base, entries))| CustodySet {
                name: format!("inc-{i}.exp"),
                set_kind: ExportSetKind::Incremental,
                base_ordinal: base,
                entries,
            })
            .collect();
        prop_assert!(prune_export_sets(&sets, keep_snapshots).is_empty());
    }

    #[test]
    fn export_manifest_serde_roundtrips(
        world in "[a-z0-9_-]{1,16}",
        header_version in 1u32..10u32,
        entries in any::<u64>(),
        base_ordinal in any::<u64>(),
        is_inc in any::<bool>(),
    ) {
        let manifest = ExportManifest {
            format: EXPORT_FORMAT.to_owned(),
            world,
            source: "ab".repeat(32),
            header_version,
            entries,
            journal_digest: "cd".repeat(32),
            nonce: "ef".repeat(16),
            set_kind: if is_inc {
                ExportSetKind::Incremental
            } else {
                ExportSetKind::Snapshot
            },
            base_ordinal,
        };
        let json = serde_json::to_string(&manifest);
        prop_assert!(json.is_ok());
        if let Ok(json) = json {
            let decoded: Result<ExportManifest, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(manifest));
        }
    }

    #[test]
    fn input_assembler_byte_by_byte_matches_bulk_for_ascii_and_csi(
        text in "[A-Za-z0-9 ]{0,32}",
        csi_param in 1u8..99u8,
        tail in "[A-Za-z0-9]{0,16}",
    ) {
        let stream = format!("{text}\x1b[{csi_param}A{tail}");
        let bytes = stream.as_bytes();
        let now = Instant::now();

        let mut bulk = InputAssembler::new(Limits::default());
        let bulk_tokens = bulk.push(bytes, now);
        prop_assert!(bulk_tokens.is_ok());
        prop_assert!(bulk.finish().is_ok());

        let mut streamed = InputAssembler::new(Limits::default());
        let mut streamed_tokens = Vec::new();
        for &b in bytes {
            let step = streamed.push(&[b], now);
            prop_assert!(step.is_ok());
            if let Ok(mut out) = step {
                streamed_tokens.append(&mut out);
            }
        }
        prop_assert!(streamed.finish().is_ok());

        if let Ok(bulk_out) = bulk_tokens {
            prop_assert_eq!(streamed_tokens, bulk_out);
        }
    }

    #[test]
    fn input_assembler_enforces_token_length_cap(
        cap in 4usize..32usize,
    ) {
        let now = Instant::now();
        let mut assembler = InputAssembler::new(Limits::new(cap, Duration::from_secs(5)));
        // Open a CSI sequence that exceeds `cap` bytes without a final byte.
        let mut oversized = vec![0x1b, b'['];
        oversized.resize(cap + 2, b'1');
        let err = assembler.push(&oversized, now);
        prop_assert_eq!(err, Err(AssemblyError::TokenTooLong { limit: cap }));
    }
}

#[test]
fn check_set_chain_rejects_empty_slice() {
    assert!(check_set_chain(&[]).is_err());
}

#[test]
fn input_assembler_deadline_eof_queue_loss_and_filter_invariants() {
    let start = Instant::now();
    let limits = Limits::new(MAX_TOKEN_BYTES, Duration::from_secs(2));

    // Incomplete CSI hits Deadline when clock advances past deadline.
    let mut asm_deadline = InputAssembler::new(limits);
    assert_eq!(asm_deadline.push(b"\x1b[1", start), Ok(Vec::new()));
    assert!(!asm_deadline.is_empty());
    assert_eq!(asm_deadline.pending_len(), 3);
    assert!(
        asm_deadline
            .check_deadline(start + Duration::from_secs(1))
            .is_ok()
    );
    assert_eq!(
        asm_deadline.check_deadline(start + Duration::from_secs(3)),
        Err(AssemblyError::IncompleteToken {
            token: b"\x1b[1".to_vec(),
            reason: IncompleteReason::Deadline,
        })
    );

    // Incomplete CSI at EOF fails with IncompleteReason::Eof.
    let mut asm_eof = InputAssembler::new(limits);
    assert_eq!(asm_eof.push(b"\x1b[", start), Ok(Vec::new()));
    assert_eq!(
        asm_eof.finish(),
        Err(AssemblyError::IncompleteToken {
            token: b"\x1b[".to_vec(),
            reason: IncompleteReason::Eof,
        })
    );

    // Queue loss clears pending buffer and returns AssemblyError::QueueLoss.
    let mut asm_loss = InputAssembler::new(limits);
    assert_eq!(asm_loss.push(b"\x1b[", start), Ok(Vec::new()));
    assert_eq!(asm_loss.queue_lost(), AssemblyError::QueueLoss);
    assert!(asm_loss.is_empty());

    // ReplyFilter consumes matching control replies while forwarding normal keys.
    let mut asm_filter = InputAssembler::new(limits);
    let mut filter = PrefixConsumeFilter {
        prefix: b"\x1b[?".to_vec(),
    };
    let forwarded = asm_filter.push_filtered(b"a\x1b[?2026;1$yb", start, &mut filter);
    assert_eq!(forwarded, Ok(vec![b"a".to_vec(), b"b".to_vec()]));
}
