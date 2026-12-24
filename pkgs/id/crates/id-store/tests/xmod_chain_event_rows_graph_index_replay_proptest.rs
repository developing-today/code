//! Cross-module property-based integration tests for `chain`, `event_rows`,
//! `graph_index` (`codec`, `types`), and `replay_graph` (Phase 4, Run 31).
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used)]

use base64::{Engine as _, engine::general_purpose::STANDARD};
use id_store::chain::{ChainError, ChainExt, MAX_AFTER, MAX_KIND_BYTES};
use id_store::graph_index::{
    AssertionKey, AuthorSeqEntry, IndexedTriple, Order, RetractionEntry, TypeTimeEntry,
    WillowEntry, author_seq_key, decode_author_seq, decode_retraction, decode_row,
    decode_type_time, decode_willow_3d, retraction_key, row_key, type_time_key, willow_3d_key,
    willow_3d_value,
};
use id_store::replay_graph::{ReplayGraph, Trust, check_id};
use p2panda_core::Hash;
use proptest::prelude::*;
use tempfile::tempdir;

fn empty_chain_ext(kind: String, after: Vec<Hash>) -> ChainExt {
    ChainExt {
        kind,
        group: None,
        after,
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn chain_ext_enforces_kind_and_after_bounds(
        kind in "[a-z][a-z0-9._-]{0,31}",
        raw_hashes in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
    ) {
        let mut unique = Vec::new();
        for raw in raw_hashes {
            let h = Hash::from_bytes(raw);
            if !unique.contains(&h) {
                unique.push(h);
            }
        }
        let valid = empty_chain_ext(kind.clone(), unique.clone());
        prop_assert!(valid.validate().is_ok());

        let empty_kind = empty_chain_ext(String::new(), Vec::new());
        prop_assert!(empty_kind.validate().is_err());

        let too_long = empty_chain_ext("k".repeat(MAX_KIND_BYTES + 1), Vec::new());
        prop_assert!(too_long.validate().is_err());

        if let Some(first) = unique.first().copied() {
            let dup = empty_chain_ext(kind, vec![first, first]);
            prop_assert!(matches!(dup.validate(), Err(ChainError::DuplicateAfter)));
        }

        let too_many_after: Vec<Hash> = (0..=MAX_AFTER)
            .map(|i| {
                let mut bytes = [0u8; 32];
                bytes[..8].copy_from_slice(&(i as u64).to_be_bytes());
                Hash::from_bytes(bytes)
            })
            .collect();
        let over_after = empty_chain_ext("custom.event".to_owned(), too_many_after);
        prop_assert!(over_after.validate().is_err());
    }

    #[test]
    fn graph_index_primary_and_secondary_codecs_round_trip(
        graph in any::<[u8; 32]>(),
        record in any::<[u8; 32]>(),
        author_pk in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        auth_ref in any::<[u8; 32]>(),
        retraction_record in any::<[u8; 32]>(),
        index in any::<u32>(),
        seq in any::<u64>(),
        payload_len in any::<u64>(),
        subject in prop::collection::vec(any::<u8>(), 1..24),
        predicate in prop::collection::vec(any::<u8>(), 1..24),
        object in prop::collection::vec(any::<u8>(), 1..24),
        type_tag in prop::collection::vec(any::<u8>(), 1..24),
        summary_bytes in prop::collection::vec(any::<u8>(), 0..32),
        willow_path in prop::collection::vec(any::<u8>(), 1..24),
        retract_whole in any::<bool>(),
    ) {
        let key = AssertionKey { record, index };
        let triple = IndexedTriple {
            key,
            graph,
            subject: subject.clone(),
            predicate,
            object,
        };
        for order in Order::ALL {
            let encoded = row_key(&triple, order);
            let decoded = decode_row(&encoded, order)?;
            prop_assert_eq!(decoded, triple.clone());
        }

        let tt = TypeTimeEntry {
            graph,
            type_tag,
            created_or_seq: seq,
            subject_id: subject,
            key,
            summary_bytes: summary_bytes.clone(),
        };
        let tt_decoded = decode_type_time(&type_time_key(&tt), &summary_bytes)?;
        prop_assert_eq!(tt_decoded, tt);

        let aseq = AuthorSeqEntry {
            graph,
            author_pk,
            seq,
            key,
        };
        let aseq_decoded = decode_author_seq(&author_seq_key(&aseq))?;
        prop_assert_eq!(aseq_decoded, aseq);

        let willow = WillowEntry {
            namespace_id: graph,
            subspace_id: author_pk,
            path: willow_path,
            timestamp: seq,
            record,
            payload_digest,
            payload_len,
            auth_ref,
        };
        let w_key = willow_3d_key(&willow);
        let w_val = willow_3d_value(&willow);
        let w_decoded = decode_willow_3d(&w_key, &w_val)?;
        prop_assert_eq!(w_decoded, willow);

        let ret = RetractionEntry {
            graph,
            target_record: record,
            target_index: if retract_whole { None } else { Some(index) },
            retraction_record,
        };
        let ret_decoded = decode_retraction(&retraction_key(&ret))?;
        prop_assert_eq!(ret_decoded, ret);
    }

    #[test]
    fn replay_graph_check_id_and_unsigned_quarantine_round_trip(
        digest in any::<[u8; 32]>(),
        payload_text in "[a-z0-9_-]{1,32}",
    ) {
        let hex_lower = hex::encode(digest);
        prop_assert!(check_id(&hex_lower).is_ok());
        prop_assert!(check_id(&hex_lower[..62]).is_err());
        let has_alpha = hex_lower.bytes().any(|b| b.is_ascii_lowercase());
        if has_alpha {
            prop_assert!(check_id(&hex_lower.to_uppercase()).is_err());
        }

        let dir = tempdir()?;
        let store = ReplayGraph::open(dir.path(), &[]).unwrap();
        // inspect() requires the payload to be standard-alphabet base64.
        let payload_b64 = STANDARD.encode(payload_text.as_bytes());
        let raw = format!(
            r#"{{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":null,"issuer":null,"payload":"{payload_b64}","signature":null}}"#
        );
        let ev = store.put(raw.as_bytes(), None).unwrap();
        prop_assert_eq!(ev.trust, Trust::Unsigned);
        prop_assert!(store.contains(&ev.id).unwrap());
        prop_assert!(store.get(&ev.id, false).is_err());
        let (fetched, bytes) = store.get(&ev.id, true).unwrap();
        prop_assert_eq!(fetched.id, ev.id.clone());
        prop_assert_eq!(bytes, raw.as_bytes());
        let page_pinned = store.page(None, false).unwrap();
        prop_assert!(page_pinned.is_empty());
        let page_all = store.page(None, true).unwrap();
        prop_assert_eq!(page_all, vec![ev.id]);
    }
}
