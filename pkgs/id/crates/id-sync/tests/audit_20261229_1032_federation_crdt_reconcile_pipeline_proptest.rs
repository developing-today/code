#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based audit suite for the federation CRDT
//! reconciliation pipeline (`b32_ingest_gate` -> `b07_conflict_report` ->
//! `b08_sync_scope` -> `b09_anti_entropy` + `record_join`) in `id-sync`
//! (Crate Audit 1A, Run 1032, Refs #4406, #25105).
//!
//! Verifies:
//! - Anti-entropy convergence and idempotence between two `Replica`s over
//!   arbitrary multi-object version sets within a shared `SyncScopeConfig`.
//! - Concurrent forks produce open `ConflictReport`s on both replicas with
//!   identical head sets and never block unrelated objects from converging.
//! - Out-of-scope versions are withheld by B08 `SyncScopeConfig` (`OutsideScope`)
//!   while in-scope versions still converge cleanly.
//! - `record_join::is_joined_record` and `check_join` refuse tampered joined
//!   record payloads (`BodyNotEnvelope`, `EventIdMismatch`, `ObjectMismatch`,
//!   `SignerMismatch`) deterministically.


use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, IngestOutcome, ObjectId, RetentionPolicy, VersionHeader,
};
use id_sync::federation::slices::b08_sync_scope::{Exclusion, SyncScopeConfig};
use id_sync::federation::slices::b09_anti_entropy::{Replica, divergence, reconcile};
use id_sync::federation::slices::b32_ingest_gate::{
    EventId, FreshnessWindow, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

const NOW: u64 = 10_000;
const SCOPE_MAIN: &str = "fleet/sync";
const SCOPE_OTHER: &str = "fleet/private";
const DOMAIN: &str = "trust/internal";

fn make_replica(name: &str, keys: &[(&str, &SigningKey, &[&str])]) -> Replica {
    let signers = keys
        .iter()
        .map(|(identity, key, scopes)| SignerAuthorization {
            identity: (*identity).to_owned(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
        })
        .collect();
    let store = ConflictStore::new(
        signers,
        FreshnessWindow {
            max_age: 3_600,
            max_future_skew: 60,
        },
        RetentionPolicy { retain_for: 86_400 },
    );
    Replica::new(name, DOMAIN, store)
}

fn version_envelope(
    key: &SigningKey,
    signer: &str,
    scope: &str,
    object_id: ObjectId,
    parents: Vec<EventId>,
    body: Vec<u8>,
    event_id: EventId,
    issued_at: u64,
) -> id_sync::federation::slices::b32_ingest_gate::Envelope {
    let header = VersionHeader {
        object_id,
        resolves: None,
        parents,
        body,
    };
    let payload = header.encode();
    sign_envelope(key, signer, scope, &payload, event_id, issued_at)
}

proptest! {
    #[test]
    fn anti_entropy_converges_and_is_idempotent_across_multi_object_writes(
        count_a in 1u8..=4u8,
        count_b in 1u8..=4u8,
        body_seed in any::<u8>(),
    ) {
        let key_a = SigningKey::from_bytes(&[11u8; 32]);
        let key_b = SigningKey::from_bytes(&[12u8; 32]);
        let auth = [
            ("alice", &key_a, &[SCOPE_MAIN][..]),
            ("bob", &key_b, &[SCOPE_MAIN][..]),
        ];
        let mut rep_a = make_replica("node-a", &auth);
        let mut rep_b = make_replica("node-b", &auth);

        // Disjoint linear chains on separate objects on each replica.
        let mut prev_a: Option<EventId> = None;
        let obj_a: ObjectId = [0xA1; 32];
        for step in 0..count_a {
            let eid = [0x10u8.wrapping_add(step); 32];
            let env = version_envelope(
                &key_a,
                "alice",
                SCOPE_MAIN,
                obj_a,
                prev_a.into_iter().collect(),
                vec![body_seed, step],
                eid,
                NOW,
            );
            prop_assert_eq!(rep_a.produce(&env, NOW), Ok(IngestOutcome::Applied));
            prev_a = Some(eid);
        }

        let mut prev_b: Option<EventId> = None;
        let obj_b: ObjectId = [0xB2; 32];
        for step in 0..count_b {
            let eid = [0x50u8.wrapping_add(step); 32];
            let env = version_envelope(
                &key_b,
                "bob",
                SCOPE_MAIN,
                obj_b,
                prev_b.into_iter().collect(),
                vec![body_seed.wrapping_add(1), step],
                eid,
                NOW,
            );
            prop_assert_eq!(rep_b.produce(&env, NOW), Ok(IngestOutcome::Applied));
            prev_b = Some(eid);
        }

        let cfg = SyncScopeConfig::new(SCOPE_MAIN, DOMAIN);
        let first_pass = reconcile(&mut rep_a, &mut rep_b, &cfg, NOW + 1);
        prop_assert_eq!(first_pass.forward.accepted_count(), usize::from(count_a));
        prop_assert_eq!(first_pass.backward.accepted_count(), usize::from(count_b));
        prop_assert_eq!(first_pass.forward.rejected_count(), 0);
        prop_assert_eq!(first_pass.backward.rejected_count(), 0);

        // Both replicas now have identical inventories and zero divergence.
        prop_assert_eq!(rep_a.inventory(), rep_b.inventory());
        prop_assert!(divergence(&rep_a.inventory(), &rep_b.inventory()).is_empty());

        // Second reconciliation pass must be completely quiet (idempotent).
        let second_pass = reconcile(&mut rep_a, &mut rep_b, &cfg, NOW + 2);
        prop_assert!(second_pass.is_quiet());
        prop_assert_eq!(second_pass.total_sent(), 0);
        prop_assert_eq!(second_pass.diverged_object_count(), 0);
    }

    #[test]
    fn concurrent_fork_creates_open_conflict_without_blocking_unrelated_objects(
        body_a in prop::collection::vec(any::<u8>(), 1..=16),
        body_b in prop::collection::vec(any::<u8>(), 1..=16),
        unrelated_body in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let key_a = SigningKey::from_bytes(&[21u8; 32]);
        let key_b = SigningKey::from_bytes(&[22u8; 32]);
        let auth = [
            ("alice", &key_a, &[SCOPE_MAIN][..]),
            ("bob", &key_b, &[SCOPE_MAIN][..]),
        ];
        let mut rep_a = make_replica("node-a", &auth);
        let mut rep_b = make_replica("node-b", &auth);

        let shared_obj: ObjectId = [0xC3; 32];
        let unrelated_obj: ObjectId = [0xD4; 32];
        let root_id: EventId = [0x01; 32];
        let fork_a: EventId = [0x02; 32];
        let fork_b: EventId = [0x03; 32];
        let clean_id: EventId = [0x04; 32];

        // Common root on both replicas.
        let root = version_envelope(&key_a, "alice", SCOPE_MAIN, shared_obj, vec![], vec![0], root_id, NOW);
        prop_assert_eq!(rep_a.produce(&root, NOW), Ok(IngestOutcome::Applied));
        prop_assert_eq!(rep_b.produce(&root, NOW), Ok(IngestOutcome::Applied));

        // Concurrent child versions on shared_obj + an unrelated object write on rep_a.
        let env_a = version_envelope(&key_a, "alice", SCOPE_MAIN, shared_obj, vec![root_id], body_a, fork_a, NOW + 1);
        let env_b = version_envelope(&key_b, "bob", SCOPE_MAIN, shared_obj, vec![root_id], body_b, fork_b, NOW + 1);
        let env_clean = version_envelope(&key_a, "alice", SCOPE_MAIN, unrelated_obj, vec![], unrelated_body, clean_id, NOW + 1);

        prop_assert_eq!(rep_a.produce(&env_a, NOW + 1), Ok(IngestOutcome::Applied));
        prop_assert_eq!(rep_a.produce(&env_clean, NOW + 1), Ok(IngestOutcome::Applied));
        prop_assert_eq!(rep_b.produce(&env_b, NOW + 1), Ok(IngestOutcome::Applied));

        let cfg = SyncScopeConfig::new(SCOPE_MAIN, DOMAIN);
        let ex = reconcile(&mut rep_a, &mut rep_b, &cfg, NOW + 2);
        prop_assert_eq!(ex.forward.rejected_count(), 0);
        prop_assert_eq!(ex.backward.rejected_count(), 0);

        // Both replicas detect the exact same two-head divergence on shared_obj.
        prop_assert!(rep_a.store().is_diverged(&shared_obj));
        prop_assert!(rep_b.store().is_diverged(&shared_obj));
        prop_assert_eq!(rep_a.store().heads(&shared_obj), vec![fork_a, fork_b]);
        prop_assert_eq!(rep_b.store().heads(&shared_obj), vec![fork_a, fork_b]);

        // Unrelated object still converged cleanly with a single head and no conflict.
        prop_assert!(!rep_b.store().is_diverged(&unrelated_obj));
        prop_assert_eq!(rep_b.store().heads(&unrelated_obj), vec![clean_id]);
    }

    #[test]
    fn scope_boundary_withholds_out_of_scope_versions_while_syncing_in_scope(
        seed_in in 1u8..=100u8,
        seed_out in 101u8..=200u8,
    ) {
        let key_a = SigningKey::from_bytes(&[31u8; 32]);
        let auth = [("alice", &key_a, &[SCOPE_MAIN, SCOPE_OTHER][..])];
        let mut rep_a = make_replica("node-a", &auth);
        let mut rep_b = make_replica("node-b", &auth);

        let eid_in: EventId = [seed_in; 32];
        let eid_out: EventId = [seed_out; 32];
        let env_in = version_envelope(&key_a, "alice", SCOPE_MAIN, [0xE1; 32], vec![], vec![1], eid_in, NOW);
        let env_out = version_envelope(&key_a, "alice", SCOPE_OTHER, [0xE2; 32], vec![], vec![2], eid_out, NOW);

        prop_assert_eq!(rep_a.produce(&env_in, NOW), Ok(IngestOutcome::Applied));
        prop_assert_eq!(rep_a.produce(&env_out, NOW), Ok(IngestOutcome::Applied));

        let cfg = SyncScopeConfig::new(SCOPE_MAIN, DOMAIN);
        let ex = reconcile(&mut rep_a, &mut rep_b, &cfg, NOW + 1);

        prop_assert_eq!(ex.forward.offer.send, vec![eid_in]);
        prop_assert_eq!(ex.forward.offer.withheld, vec![(eid_out, Exclusion::OutsideScope)]);
        prop_assert!(rep_b.inventory().contains(&eid_in));
        prop_assert!(!rep_b.inventory().contains(&eid_out));
    }

    #[test]
    fn record_join_accepts_valid_signed_record_and_refuses_every_mismatch(
        graph_byte in 1u8..=250u8,
        key_byte in 1u8..=250u8,
        note_body in "[a-z0-9 ]{1,24}",
    ) {
        let graph = [graph_byte; 32];
        let other_graph = [graph_byte.wrapping_add(1); 32];
        let key = SigningKey::from_bytes(&[key_byte; 32]);
        let other_key = SigningKey::from_bytes(&[key_byte.wrapping_add(1); 32]);
        let vk = key.verifying_key().to_bytes();
        let other_vk = other_key.verifying_key().to_bytes();

        let record = GraphRecord::new(
            LogicalGraphId::new(graph),
            vec![Triple::new(
                Term::typed(1, b"urn:audit:1032".to_vec()),
                Term::typed(2, b"body".to_vec()),
                Term::typed(3, note_body.into_bytes()),
            )],
        );
        let signed = record.sign("namespace/audit", "alice", &key).expect("sign record");
        let bytes = signed.envelope.canonical_bytes().expect("canonical bytes");
        let digest = *blake3::hash(&bytes).as_bytes();

        // Valid join passes cleanly.
        prop_assert!(is_joined_record(&digest, &bytes));
        prop_assert_eq!(check_join(&digest, &vk, &graph, &bytes), Ok(()));

        // Wrong event_id -> EventIdMismatch.
        let mut wrong_event = digest;
        wrong_event[0] ^= 0xFF;
        prop_assert_eq!(
            check_join(&wrong_event, &vk, &graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );

        // Wrong object_id -> ObjectMismatch.
        prop_assert_eq!(
            check_join(&digest, &vk, &other_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );

        // Wrong verifying_key -> SignerMismatch.
        prop_assert_eq!(
            check_join(&digest, &other_vk, &graph, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );

        // Non-envelope bytes addressed by their own digest -> BodyNotEnvelope.
        let junk = b"not-a-record-envelope";
        let junk_id = *blake3::hash(junk).as_bytes();
        prop_assert!(is_joined_record(&junk_id, junk));
        prop_assert_eq!(
            check_join(&junk_id, &vk, &graph, junk),
            Err(JoinRefusal::BodyNotEnvelope)
        );
    }
}
