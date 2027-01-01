#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based and boundary tests for [`id_sync::replay`]
//! (`ReplayGraph` trust tiers, predecessor links, `Replica` slot/writer
//! policies, `check_id`, and `Progress` accounting).

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer as _, SigningKey};
use id_core::graph::term::ObjectRef;
use id_sync::replay::{
    ALPN, DEFAULT_MAX_CONCURRENT_SLOTS, Progress, ReplayGraph, Replica, Trust, check_id,
};
use iroh::EndpointId;
use proptest::prelude::*;
use tempfile::tempdir;

fn hex_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn sign_public_replay(key: &SigningKey, previous: Option<&str>, payload: &[u8]) -> String {
    let issuer = hex_bytes(&key.verifying_key().to_bytes());
    let body = format!(
        r#"{{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":{},"issuer":"{}","payload":"{}"}}"#,
        serde_json::to_string(&previous).unwrap(),
        issuer,
        STANDARD.encode(payload)
    );
    let sig = hex_bytes(&key.sign(body.as_bytes()).to_bytes());
    format!(r#"{},"signature":"{}"}}"#, &body[..body.len() - 1], sig)
}

proptest! {
    #[test]
    fn prop_progress_accounting_invariants(
        copied in any::<usize>(),
        quarantined in any::<usize>(),
        next in proptest::option::of("[0-9a-f]{64}"),
    ) {
        let progress = Progress {
            next: next.clone(),
            copied,
            quarantined,
        };
        prop_assert_eq!(progress.is_complete(), next.is_none());
        prop_assert_eq!(progress.pinned(), copied.saturating_sub(quarantined));
        prop_assert!(progress.pinned() <= copied);
    }

    #[test]
    fn prop_check_id_accepts_64_lower_hex_and_rejects_malformed(
        valid in "[0-9a-f]{64}",
        short in "[0-9a-f]{0,63}",
        bad_char in "[g-zG-Z]{1,4}",
    ) {
        prop_assert!(check_id(&valid).is_ok());
        prop_assert!(check_id(&short).is_err());
        let with_bad = format!("{}{}", &valid[..64 - bad_char.len()], bad_char);
        prop_assert!(check_id(&with_bad).is_err());
    }

    #[test]
    fn prop_replay_graph_pinned_and_untrusted_roundtrip(
        pin_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        payload_a in prop::collection::vec(any::<u8>(), 0..64),
        payload_b in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let pin_key = SigningKey::from_bytes(&pin_seed);
        let pin_hex = hex_bytes(&pin_key.verifying_key().to_bytes());
        let dir = tempdir().unwrap();
        let graph = ReplayGraph::open(dir.path(), &[pin_hex]).unwrap();

        let first_wire = sign_public_replay(&pin_key, None, &payload_a);
        let first = graph.put(first_wire.as_bytes(), None).unwrap();
        prop_assert_eq!(first.trust, Trust::Pinned);
        prop_assert!(graph.contains(&first.id).unwrap());
        prop_assert!(graph.predecessor(&first.id).unwrap().is_none());
        prop_assert_eq!(graph.get(&first.id, false).unwrap().1, first_wire.as_bytes());

        let child_wire = sign_public_replay(&pin_key, Some(&first.id), &payload_b);
        let child = graph.put(child_wire.as_bytes(), None).unwrap();
        prop_assert_eq!(child.trust, Trust::Pinned);
        let pred_edge = graph
            .predecessor(&child.id)
            .unwrap()
            .expect("child carries a predecessor edge");
        match pred_edge.predecessor {
            ObjectRef::Content(cid) => {
                let mut expected = [0u8; 32];
                for (i, byte) in expected.iter_mut().enumerate() {
                    *byte = u8::from_str_radix(&first.id[2 * i..2 * i + 2], 16).unwrap();
                }
                prop_assert_eq!(cid.digest(), &expected);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected content predecessor ref, got {other:?}"
                )));
            }
        }

        // Different unpinned signer is quarantined unless include_untrusted is true.
        if other_seed != pin_seed {
            let other_key = SigningKey::from_bytes(&other_seed);
            let other_wire = sign_public_replay(&other_key, None, &payload_a);
            let other = graph.put(other_wire.as_bytes(), None).unwrap();
            prop_assert_ne!(other.trust, Trust::Pinned);
            prop_assert!(graph.get(&other.id, false).is_err());
            prop_assert_eq!(graph.get(&other.id, true).unwrap().1, other_wire.as_bytes());
        }
    }

    #[test]
    fn prop_replica_slot_clamping_and_writer_membership(
        writer_seed in any::<[u8; 32]>(),
        outsider_seed in any::<[u8; 32]>(),
        requested_slots in 0usize..=32,
    ) {
        let writer_id = EndpointId::from_bytes(
            &SigningKey::from_bytes(&writer_seed).verifying_key().to_bytes(),
        )
        .unwrap();
        let outsider_id = EndpointId::from_bytes(
            &SigningKey::from_bytes(&outsider_seed)
                .verifying_key()
                .to_bytes(),
        )
        .unwrap();

        let dir = tempdir().unwrap();
        let replica = Replica::open_with_slots(dir.path(), &[], &[writer_id], requested_slots)
            .unwrap();
        prop_assert_eq!(replica.available_slots(), requested_slots.max(1));
        prop_assert_eq!(replica.writer_count(), 1);
        prop_assert!(replica.is_writer(&writer_id));
        if outsider_id != writer_id {
            prop_assert!(!replica.is_writer(&outsider_id));
        }
    }
}

#[test]
fn replica_default_slots_and_alpn_constants() {
    assert_eq!(ALPN, b"/id/replay/1");
    let dir = tempdir().unwrap();
    let replica = Replica::open(dir.path(), &[], &[]).unwrap();
    assert_eq!(replica.available_slots(), DEFAULT_MAX_CONCURRENT_SLOTS);
    assert_eq!(replica.writer_count(), 0);
}
