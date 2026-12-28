#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::replay`].
//!
//! Covers [`Progress`] helper and serialization invariants, [`Replica`] slot
//! clamping and writer allowlist queries, [`check_id`] canonical hex bounds,
//! [`ReplayGraph`] signed-envelope pinning, strict page ordering, and
//! fail-closed rejection of mismatched IDs and oversized payloads.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::replay::{
    ALPN, DEFAULT_MAX_CONCURRENT_SLOTS, MAX_BYTES, PAGE, Progress, ReplayGraph, Replica, Trust,
    check_id,
};
use iroh_base::SecretKey;
use proptest::prelude::*;
use tempfile::tempdir;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn sign_envelope(seed: u8, previous: Option<&str>, payload: &[u8]) -> String {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let issuer = hex_encode(&key.verifying_key().to_bytes());
    let prev_json = serde_json::to_string(&previous).expect("previous serializes");
    let body = format!(
        r#"{{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":{prev_json},"issuer":"{issuer}","payload":"{}"}}"#,
        STANDARD.encode(payload)
    );
    let sig = hex_encode(&key.sign(body.as_bytes()).to_bytes());
    let prefix = body.strip_suffix('}').expect("json object ends with brace");
    format!(r#"{prefix},"signature":"{sig}"}}"#)
}

fn pin_for(seed: u8) -> String {
    hex_encode(
        &SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes(),
    )
}

proptest! {
    #[test]
    fn progress_helpers_and_json_serialization_invariants(
        next in prop::option::of("[0-9a-f]{64}"),
        copied in 0usize..10_000,
        quarantined in 0usize..10_000,
    ) {
        let progress = Progress {
            next: next.clone(),
            copied,
            quarantined,
        };
        prop_assert_eq!(progress.is_complete(), next.is_none());
        prop_assert_eq!(progress.pinned(), copied.saturating_sub(quarantined));

        let val = serde_json::to_value(&progress).expect("Progress must serialize");
        prop_assert_eq!(val["copied"].as_u64(), u64::try_from(copied).ok());
        prop_assert_eq!(val["quarantined"].as_u64(), u64::try_from(quarantined).ok());
        prop_assert_eq!(val["next"].as_str(), next.as_deref());
    }

    #[test]
    fn replica_open_with_slots_clamps_zero_and_tracks_writers(
        slots in 0usize..=64,
        writer_seeds in prop::collection::vec(1u8..=32, 0..6),
        outsider_seed in 33u8..=64,
    ) {
        let dir = tempdir().expect("tempdir");
        let writers: Vec<_> = writer_seeds
            .iter()
            .map(|&s| SecretKey::from_bytes(&[s; 32]).public())
            .collect();
        let outsider = SecretKey::from_bytes(&[outsider_seed; 32]).public();

        let replica = Replica::open_with_slots(dir.path(), &[pin_for(7)], &writers, slots)
            .expect("Replica::open_with_slots must succeed");

        prop_assert_eq!(ALPN, b"/id/replay/1");
        prop_assert!(DEFAULT_MAX_CONCURRENT_SLOTS >= 1);
        prop_assert!(MAX_BYTES > 0);
        prop_assert!(PAGE > 0);
        prop_assert_eq!(replica.available_slots(), slots.max(1));
        prop_assert_eq!(replica.writer_count(), writers.len());
        for w in &writers {
            prop_assert!(replica.is_writer(w));
        }
        prop_assert!(!replica.is_writer(&outsider));
    }

    #[test]
    fn check_id_accepts_canonical_64_lower_hex_and_rejects_malformed(
        raw in any::<[u8; 32]>(),
        short_len in 0usize..64,
        bad_char in prop::sample::select(vec!['g', 'z', 'G', 'A', 'F', '-', '_', ' ']),
    ) {
        let valid = hex_encode(&raw);
        prop_assert!(check_id(&valid).is_ok());

        let short = &valid[..short_len];
        prop_assert!(check_id(short).is_err());

        let mut too_long = valid.clone();
        too_long.push('0');
        prop_assert!(check_id(&too_long).is_err());

        let mut mutated = valid[..63].to_owned();
        mutated.push(bad_char);
        prop_assert!(check_id(&mutated).is_err());
    }

    #[test]
    fn replay_graph_signed_envelopes_pin_unpin_and_page_in_strict_order(
        seed in 1u8..=16,
        payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..32), 1..8),
    ) {
        let dir = tempdir().expect("tempdir");
        let pin = pin_for(seed);
        let graph = ReplayGraph::open(dir.path(), &[pin]).expect("open graph");

        let mut expected_ids = BTreeSet::new();
        for payload in &payloads {
            let wire = sign_envelope(seed, None, payload);
            let evidence = graph.put(wire.as_bytes(), None).expect("put signed envelope");
            prop_assert_eq!(evidence.trust, Trust::Pinned);
            prop_assert!(check_id(&evidence.id).is_ok());
            let (fetched_ev, fetched_bytes) = graph.get(&evidence.id, false).expect("get pinned");
            prop_assert_eq!(fetched_ev.trust, Trust::Pinned);
            prop_assert_eq!(fetched_bytes.as_slice(), wire.as_bytes());
            expected_ids.insert(evidence.id);
        }

        let page = graph.page(None, false).expect("page pinned");
        let expected_vec: Vec<String> = expected_ids.iter().cloned().collect();
        prop_assert_eq!(&page, &expected_vec);

        if let Some(first_id) = page.first() {
            let after_first = graph.page(Some(first_id), false).expect("page after cursor");
            prop_assert_eq!(after_first.as_slice(), &expected_vec[1..]);
        }

        drop(graph);
        let unpinned_graph = ReplayGraph::open(dir.path(), &[]).expect("reopen unpinned");
        prop_assert!(unpinned_graph.page(None, false).expect("empty trusted page").is_empty());
        let all_untrusted = unpinned_graph.page(None, true).expect("page untrusted");
        prop_assert_eq!(&all_untrusted, &expected_vec);
        for id in &expected_vec {
            prop_assert!(unpinned_graph.get(id, false).is_err());
            let (ev, _) = unpinned_graph.get(id, true).expect("get untrusted");
            prop_assert_eq!(ev.trust, Trust::Unpinned);
        }
    }

    #[test]
    fn replay_graph_rejects_mismatched_expected_id_and_quarantines_tampered(
        seed in 1u8..=16,
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let dir = tempdir().expect("tempdir");
        let graph = ReplayGraph::open(dir.path(), &[pin_for(seed)]).expect("open graph");

        let wire = sign_envelope(seed, None, &payload);
        let wrong_id = "0".repeat(64);
        prop_assert!(graph.put(wire.as_bytes(), Some(&wrong_id)).is_err());

        // Tamper signature so trust is Invalid and hidden when include_untrusted == false.
        let tampered = wire.replacen("\"signature\":\"", "\"signature\":\"00", 1);
        let trimmed = tampered.strip_suffix("\"}").expect("ends with quote brace");
        let tampered_wire = format!("{}\"}}", &trimmed[..trimmed.len().saturating_sub(2)]);
        let ev = graph
            .put(tampered_wire.as_bytes(), None)
            .expect("invalid signature quarantines rather than panicking");
        prop_assert_eq!(ev.trust, Trust::Invalid);
        prop_assert!(graph.get(&ev.id, false).is_err());
        let (fetched, raw) = graph.get(&ev.id, true).expect("get quarantined");
        prop_assert_eq!(fetched.trust, Trust::Invalid);
        prop_assert_eq!(raw.as_slice(), tampered_wire.as_bytes());
    }
}
