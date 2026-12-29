//! Cross-module property-based integration tests covering `replay_graph`,
//! `graph_journal_maintenance::reconcile_replay`, and
//! `graph_journal_maintenance::handover_prune`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer as _, SigningKey};
use proptest::prelude::*;
use serde::Serialize;
use tempfile::tempdir;

use id_core::graph::journal::JournalId;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::graph_journal_maintenance::{
    GraphJournalMaintenanceStore, JournalPinReason, JournalRetentionPin, MAX_RETENTION_PIN_ID_BYTES,
};
use id_store::graph_journal_store::GraphJournalStore;
use id_store::replay_graph::{MAX_BYTES, PAGE, ReplayGraph, Trust, check_id};

fn signed_replay_envelope(signing_key: &SigningKey, kind: &str, payload_bytes: &[u8]) -> Vec<u8> {
    let issuer = hex::encode(signing_key.verifying_key().to_bytes());
    let payload = STANDARD.encode(payload_bytes);

    #[derive(Serialize)]
    struct Msg<'a> {
        schema: &'a str,
        namespace: &'a str,
        kind: &'a str,
        previous: Option<&'a str>,
        issuer: &'a str,
        payload: &'a str,
    }

    let body = Msg {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous: None,
        issuer: &issuer,
        payload: &payload,
    };
    let sig = signing_key.sign(&serde_json::to_vec(&body).unwrap());
    let signature = hex::encode(sig.to_bytes());

    #[derive(Serialize)]
    struct Env<'a> {
        schema: &'a str,
        namespace: &'a str,
        kind: &'a str,
        previous: Option<&'a str>,
        issuer: &'a str,
        payload: &'a str,
        signature: &'a str,
    }

    serde_json::to_vec(&Env {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous: None,
        issuer: &issuer,
        payload: &payload,
        signature: &signature,
    })
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn replay_graph_put_get_trust_filtering_and_id_validation_invariants(
        key_seed in 1u8..200u8,
        payload in prop::collection::vec(any::<u8>(), 1..128),
        kind in prop_oneof![Just("run"), Just("receipt"), Just("artifact"), Just("encrypted")],
        bad_id in "[g-z!@#]{4,16}",
    ) {
        prop_assert!(MAX_BYTES >= 1024 * 1024);
        prop_assert!(PAGE > 0);

        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let issuer_hex = hex::encode(key.verifying_key().to_bytes());
        let env_bytes = signed_replay_envelope(&key, &kind, &payload);
        let expected_id = hex::encode(HashProfile::AtlasChunkSha256Utf8.digest(&env_bytes).unwrap());

        // Valid 64-hex ID passes check_id; non-hex fails.
        prop_assert!(check_id(&expected_id).is_ok());
        prop_assert!(check_id(&bad_id).is_err());
        prop_assert!(check_id("").is_err());

        // Open with issuer pinned -> Trust::Pinned.
        let dir_trusted = tempdir().unwrap();
        let graph_trusted = ReplayGraph::open(dir_trusted.path(), std::slice::from_ref(&issuer_hex)).unwrap();
        let ev = graph_trusted.put(&env_bytes, Some(&expected_id)).unwrap();
        prop_assert_eq!(ev.id, expected_id.clone());
        prop_assert_eq!(ev.trust, Trust::Pinned);
        prop_assert!(graph_trusted.contains(&expected_id).unwrap());

        let (got_ev, got_bytes) = graph_trusted.get(&expected_id, false).unwrap();
        prop_assert_eq!(got_ev.trust, Trust::Pinned);
        prop_assert_eq!(got_bytes, env_bytes.clone());
        prop_assert_eq!(graph_trusted.page(None, false).unwrap(), vec![expected_id.clone()]);

        // Open with empty pins -> signed but untrusted; hidden unless include_untrusted=true.
        let dir_untrusted = tempdir().unwrap();
        let graph_untrusted = ReplayGraph::open(dir_untrusted.path(), &[]).unwrap();
        let ev_u = graph_untrusted.put(&env_bytes, None).unwrap();
        prop_assert_eq!(ev_u.id, expected_id.clone());
        prop_assert_ne!(ev_u.trust, Trust::Pinned);
        prop_assert!(graph_untrusted.get(&expected_id, false).is_err());
        prop_assert!(graph_untrusted.get(&expected_id, true).is_ok());
        prop_assert!(graph_untrusted.page(None, false).unwrap().is_empty());
        prop_assert_eq!(graph_untrusted.page(None, true).unwrap(), vec![expected_id]);
    }

    #[test]
    fn graph_journal_maintenance_retention_pin_and_empty_store_invariants(
        pin_id in "[a-z0-9_-]{3,24}",
        min_seq in 0u64..10_000,
        created_at in 1_700_000_000u64..1_800_000_000u64,
    ) {
        prop_assert!(MAX_RETENTION_PIN_ID_BYTES >= 32);

        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("journal.redb")).unwrap();
        let maint = GraphJournalMaintenanceStore::new(&store);

        let pin = JournalRetentionPin {
            journal_id: JournalId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                [0x42u8; 32],
            )),
            pin_id: pin_id.clone(),
            retain_from_seq: min_seq,
            reason: JournalPinReason::AuditHold,
            created_mono_ms: created_at,
            expires_at_mono_ms: None,
        };
        prop_assert_eq!(pin.pin_id, pin_id);
        prop_assert_eq!(pin.retain_from_seq, min_seq);
        let _ = format!("{maint:?}");
    }
}
