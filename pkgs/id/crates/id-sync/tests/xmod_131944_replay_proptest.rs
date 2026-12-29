//! Property-based and boundary tests for `id_sync::replay`.
//!
//! Covers `Progress` saturation and completion invariants, `check_id` canonical
//! 64-lowercase-hex validation, `Replica` concurrency-slot clamping and writer
//! allowlist tracking, and `ReplayGraph` signed-envelope trust classification,
//! round-trip retrieval, and strictly ascending pagination (Refs #4406).

use std::collections::BTreeSet;

use anyhow::Result;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::replay::{
    ALPN, DEFAULT_MAX_CONCURRENT_SLOTS, MAX_BYTES, PAGE, Progress, ReplayGraph, Replica, Trust,
    check_id,
};
use iroh_base::{EndpointId, SecretKey};
use proptest::prelude::*;
use tempfile::tempdir;

fn to_prop_err(err: impl std::fmt::Display) -> TestCaseError {
    TestCaseError::fail(format!("{err}"))
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

fn endpoint_from_seed(seed: u8) -> EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

fn issuer_hex(seed: u8) -> String {
    let key = SigningKey::from_bytes(&[seed; 32]);
    encode_hex(&key.verifying_key().to_bytes())
}

fn sign_envelope(seed: u8, previous: Option<&str>, payload: &[u8]) -> Result<String> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let issuer = encode_hex(&key.verifying_key().to_bytes());
    let prev_json = serde_json::to_string(&previous)?;
    let body = format!(
        r#"{{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":{prev_json},"issuer":"{issuer}","payload":"{}"}}"#,
        STANDARD.encode(payload)
    );
    let sig = encode_hex(&key.sign(body.as_bytes()).to_bytes());
    let prefix = body
        .strip_suffix('}')
        .ok_or_else(|| anyhow::anyhow!("body missing closing brace"))?;
    Ok(format!(r#"{prefix},"signature":"{sig}"}}"#))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn progress_pinned_saturates_and_is_complete_matches_next_cursor(
        copied in any::<usize>(),
        quarantined in any::<usize>(),
        next in prop::option::of("[0-9a-f]{64}"),
    ) {
        let progress = Progress {
            next: next.clone(),
            copied,
            quarantined,
        };

        prop_assert_eq!(progress.is_complete(), next.is_none());
        prop_assert_eq!(progress.pinned(), copied.saturating_sub(quarantined));
        prop_assert!(progress.pinned() <= copied);

        let serialized = serde_json::to_value(&progress).map_err(to_prop_err)?;
        prop_assert_eq!(
            serialized.get("next").and_then(serde_json::Value::as_str),
            next.as_deref()
        );
        prop_assert_eq!(
            serialized.get("copied").and_then(serde_json::Value::as_u64),
            u64::try_from(copied).ok()
        );
        prop_assert_eq!(
            serialized.get("quarantined").and_then(serde_json::Value::as_u64),
            u64::try_from(quarantined).ok()
        );
    }

    #[test]
    fn check_id_accepts_canonical_64_lowercase_hex_and_rejects_malformed(
        valid in "[0-9a-f]{64}",
        short in "[0-9a-f]{0,63}",
        overlong in "[0-9a-f]{65,80}",
        upper_prefix in "[A-F]",
    ) {
        prop_assert!(check_id(&valid).is_ok());
        prop_assert!(check_id(&short).is_err());
        prop_assert!(check_id(&overlong).is_err());

        let with_upper = format!("{upper_prefix}{}", &valid[1..]);
        prop_assert!(check_id(&with_upper).is_err());

        let with_space = format!(" {valid}");
        prop_assert!(check_id(&with_space).is_err());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn replica_open_with_slots_clamps_zero_and_tracks_writer_membership(
        slots in 0usize..=64,
        writer_seeds in prop::collection::vec(1_u8..=40, 0..=8),
        non_writer_seed in 41_u8..=80,
    ) {
        let dir = tempdir().map_err(to_prop_err)?;
        let writers: Vec<EndpointId> = writer_seeds
            .iter()
            .map(|&s| endpoint_from_seed(s))
            .collect();
        let non_writer = endpoint_from_seed(non_writer_seed);

        let replica = Replica::open_with_slots(dir.path(), &[], &writers, slots)
            .map_err(to_prop_err)?;
        let cloned = replica.clone();

        prop_assert_eq!(replica.available_slots(), slots.max(1));
        prop_assert_eq!(cloned.available_slots(), slots.max(1));
        prop_assert_eq!(replica.writer_count(), writers.len());
        prop_assert_eq!(cloned.writer_count(), writers.len());

        for writer in &writers {
            prop_assert!(replica.is_writer(writer));
            prop_assert!(cloned.is_writer(writer));
        }
        prop_assert!(!replica.is_writer(&non_writer));
        prop_assert!(!cloned.is_writer(&non_writer));
    }

    #[test]
    fn replay_graph_signed_envelopes_roundtrip_trust_and_pagination(
        pinned_seed in 1_u8..=50,
        unpinned_seed in 51_u8..=100,
        payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=48), 1..=4),
    ) {
        let dir = tempdir().map_err(to_prop_err)?;
        let pins = [issuer_hex(pinned_seed)];
        let graph = ReplayGraph::open(dir.path(), &pins).map_err(to_prop_err)?;

        let mut pinned_ids = BTreeSet::new();
        let mut prev: Option<String> = None;

        for payload in &payloads {
            let wire = sign_envelope(pinned_seed, prev.as_deref(), payload).map_err(to_prop_err)?;
            let ev = graph.put(wire.as_bytes(), None).map_err(to_prop_err)?;
            prop_assert_eq!(ev.trust, Trust::Pinned);
            prop_assert!(graph.contains(&ev.id).map_err(to_prop_err)?);

            let (fetched, raw) = graph.get(&ev.id, false).map_err(to_prop_err)?;
            prop_assert_eq!(fetched.trust, Trust::Pinned);
            prop_assert_eq!(raw, wire.as_bytes());

            // Idempotent re-put with explicit expected ID succeeds.
            let again = graph
                .put(wire.as_bytes(), Some(&ev.id))
                .map_err(to_prop_err)?;
            prop_assert_eq!(&again.id, &ev.id);

            prev = Some(ev.id.clone());
            pinned_ids.insert(ev.id);
        }

        // Unpinned issuer is quarantined: hidden when include_untrusted == false, visible when true.
        let unpinned_wire = sign_envelope(unpinned_seed, None, b"unpinned").map_err(to_prop_err)?;
        let unpinned_ev = graph
            .put(unpinned_wire.as_bytes(), None)
            .map_err(to_prop_err)?;
        prop_assert_eq!(unpinned_ev.trust, Trust::Unpinned);
        prop_assert!(graph.get(&unpinned_ev.id, false).is_err());
        let (_, unpinned_raw) = graph.get(&unpinned_ev.id, true).map_err(to_prop_err)?;
        prop_assert_eq!(unpinned_raw, unpinned_wire.as_bytes());

        // Pinned-only page lists strictly ascending pinned IDs and excludes quarantined entries.
        let trusted_page = graph.page(None, false).map_err(to_prop_err)?;
        let expected_pinned: Vec<String> = pinned_ids.iter().cloned().collect();
        prop_assert_eq!(&trusted_page, &expected_pinned);
        prop_assert!(trusted_page.windows(2).all(|w| w[0] < w[1]));

        // Full page includes both pinned and quarantined IDs in strictly ascending order.
        let all_page = graph.page(None, true).map_err(to_prop_err)?;
        prop_assert!(all_page.len() <= PAGE);
        prop_assert!(all_page.windows(2).all(|w| w[0] < w[1]));
        prop_assert!(all_page.contains(&unpinned_ev.id));
        for id in &pinned_ids {
            prop_assert!(all_page.contains(id));
        }
    }
}

#[test]
fn constants_and_default_replica_slots() -> Result<()> {
    assert_eq!(ALPN, b"/id/replay/1");
    assert_eq!(DEFAULT_MAX_CONCURRENT_SLOTS, 8);

    let dir_default = tempdir()?;
    let default_replica = Replica::open(dir_default.path(), &[], &[])?;
    assert_eq!(
        default_replica.available_slots(),
        DEFAULT_MAX_CONCURRENT_SLOTS
    );
    assert_eq!(default_replica.writer_count(), 0);

    let dir_zero = tempdir()?;
    let clamped_replica = Replica::open_with_slots(dir_zero.path(), &[], &[], 0)?;
    assert_eq!(clamped_replica.available_slots(), 1);
    Ok(())
}

#[test]
fn progress_boundary_usize_max_and_zero() {
    let underflow_guard = Progress {
        next: Some("0".repeat(64)),
        copied: 0,
        quarantined: usize::MAX,
    };
    assert!(!underflow_guard.is_complete());
    assert_eq!(underflow_guard.pinned(), 0);

    let max_pinned = Progress {
        next: None,
        copied: usize::MAX,
        quarantined: 0,
    };
    assert!(max_pinned.is_complete());
    assert_eq!(max_pinned.pinned(), usize::MAX);
}

#[test]
fn replay_graph_rejects_oversized_payload_and_wrong_expected_id() -> Result<()> {
    let dir = tempdir()?;
    let pins = [issuer_hex(7)];
    let graph = ReplayGraph::open(dir.path(), &pins)?;

    let oversized = vec![b'x'; MAX_BYTES.saturating_add(1)];
    assert!(graph.put(&oversized, None).is_err());

    let wire = sign_envelope(7, None, b"hello")?;
    let wrong_id = "0".repeat(64);
    assert!(graph.put(wire.as_bytes(), Some(&wrong_id)).is_err());
    Ok(())
}
