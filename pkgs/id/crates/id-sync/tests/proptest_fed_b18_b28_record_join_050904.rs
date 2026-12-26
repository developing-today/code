#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Property-based tests for `federation::slices::b18_query_privacy`,
//! `federation::slices::b28_takeover_response`, and `federation::record_join`.
//! Refs #4406, #20785.

use id_sync::federation::slices::b20_request_identity::RequestId;
use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use id_sync::federation::slices::b02_key_revocation::RevalidationEvidence;
use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, release,
};
use id_sync::federation::slices::b28_takeover_response::{
    Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn b18_release_partitions_candidates_and_gate_enforces_exact_disclosure(
        req_id in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        allowed_peers in proptest::collection::btree_set(any::<[u8; 32]>(), 1..5),
        extra_peers in proptest::collection::vec(any::<[u8; 32]>(), 0..5),
        disclose_limit in any::<bool>(),
        disclose_deadline in any::<bool>(),
        disclose_origin in any::<bool>(),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        now in 100u64..10_000,
        ttl in 1u64..5_000,
    ) {
        let mut fields: BTreeSet<Field> = Field::REQUIRED.into_iter().collect();
        if disclose_limit {
            fields.insert(Field::Limit);
        }
        if disclose_deadline {
            fields.insert(Field::Deadline);
        }
        if disclose_origin {
            fields.insert(Field::Origin);
        }
        let all_disclosed = fields.len() == Field::ALL.len();
        let decision = if all_disclosed {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };

        let scope = b"scope/public".to_vec();
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: allowed_peers.clone(),
                fields: fields.clone(),
                retention_secs,
                relay: false,
                decision,
            }),
        );
        let policy = PrivacyPolicy::new(scopes).unwrap();

        let query = Query {
            request_id: RequestId(req_id),
            origin,
            scope,
            terms: b"find:notes".to_vec(),
            limit: Some(10),
            expires_at: now + ttl,
        };

        // Expired query is always refused.
        prop_assert_eq!(
            release(&policy, &query, &[], now + ttl),
            Err(ReleaseError::Expired)
        );

        let mut candidates: Vec<[u8; 32]> = allowed_peers.iter().copied().collect();
        candidates.extend(extra_peers.iter().copied());
        let unique_candidates: BTreeSet<[u8; 32]> = candidates.iter().copied().collect();

        let rel = release(&policy, &query, &candidates, now).unwrap();
        let send_keys: BTreeSet<[u8; 32]> = rel.sends.keys().copied().collect();
        let withheld_keys: BTreeSet<[u8; 32]> = rel.withheld.keys().copied().collect();

        // Disjoint partition of deduplicated candidates.
        prop_assert!(send_keys.is_disjoint(&withheld_keys));
        let union: BTreeSet<[u8; 32]> = send_keys.union(&withheld_keys).copied().collect();
        prop_assert_eq!(union, unique_candidates);

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), rel.sends.len());

        for (peer, disc) in &rel.sends {
            prop_assert!(disc.fields().is_subset(&fields));
            prop_assert!(gate.send(*peer, disc, now).is_ok());

            // Tampered disclosure is refused with Mismatch.
            let mut tampered = disc.clone();
            tampered.terms.push(0x42);
            prop_assert_eq!(gate.send(*peer, &tampered, now), Err(GateError::Mismatch));

            // At expiry is refused with Expired.
            prop_assert_eq!(gate.send(*peer, disc, now + ttl), Err(GateError::Expired));
        }

        // Pruning at expiry drops held releases while preserving the send log.
        let sent_before_prune = gate.sent().len();
        gate.prune(now + ttl);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), sent_before_prune);
    }

    #[test]
    fn b18_policy_rejects_zero_or_over_ceiling_retention(
        peer in any::<[u8; 32]>(),
        over in 1u64..=10_000,
    ) {
        let mut recipients = BTreeSet::new();
        recipients.insert(peer);
        let fields: BTreeSet<Field> = Field::ALL.into_iter().collect();

        let mut zero_map = BTreeMap::new();
        zero_map.insert(
            b"s".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: fields.clone(),
                retention_secs: 0,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(zero_map),
            Err(PolicyError::ZeroRetention { scope: b"s".to_vec() })
        );

        let mut over_map = BTreeMap::new();
        over_map.insert(
            b"s".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients,
                fields,
                retention_secs: MAX_RETENTION_SECS + over,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(over_map),
            Err(PolicyError::RetentionAboveCeiling { scope: b"s".to_vec() })
        );
    }

    #[test]
    fn b28_takeover_partitions_blast_radius_and_blocks_hostile_server(
        key1 in any::<[u8; 32]>(),
        key2 in any::<[u8; 32]>(),
        obj1 in any::<[u8; 32]>(),
        obj2 in any::<[u8; 32]>(),
        t_prior in 10u64..100,
        t_suspect in 100u64..200,
        t_declare in 200u64..300,
    ) {
        prop_assume!(key1 != key2);
        let mut responder = TakeoverResponder::new();
        responder.enroll_server("srv-1", key1, 1).unwrap();
        responder.rotate("srv-1", key2, 5, 20).unwrap();

        responder
            .admit("rec-prior", obj1, key1, "srv-1", t_prior, None, b"p".to_vec())
            .unwrap();
        responder
            .admit("rec-suspect", obj2, key2, "srv-1", t_suspect, None, b"s".to_vec())
            .unwrap();

        let blast = responder
            .declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: "srv-1".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: t_suspect,
                },
                t_declare,
            )
            .unwrap();

        let prior = blast.in_window(Window::Prior);
        let suspect = blast.in_window(Window::Suspect);
        prop_assert!(prior.contains("rec-prior"));
        prop_assert!(suspect.contains("rec-suspect"));
        prop_assert!(prior.is_disjoint(&suspect));
        prop_assert_eq!(prior.len() + suspect.len(), blast.records.len());

        // Subsequent admission from the hostile server is refused.
        let refused = responder.admit(
            "rec-after",
            obj1,
            key2,
            "srv-1",
            t_declare + 1,
            None,
            b"a".to_vec(),
        );
        prop_assert!(matches!(
            refused,
            Err(TakeoverError::Refused(
                Refusal::RevokedKey | Refusal::DisabledPeer | Refusal::HostileLineage
            ))
        ));

        // Independent witness covering t_prior clears rec-prior.
        let cleared = responder.revalidate(
            "rec-prior",
            &RevalidationEvidence::WitnessedGoodThrough { through: t_prior },
            t_declare + 2,
        );
        prop_assert!(cleared.is_ok());
    }

    #[test]
    fn record_join_accepts_valid_signed_record_and_rejects_field_mismatches(
        key_bytes in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        flip_idx in 0usize..32,
        payload in proptest::collection::vec(any::<u8>(), 1..64),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let vk = key.verifying_key().to_bytes();
        let record = GraphRecord::new(
            LogicalGraphId::new(graph_bytes),
            vec![Triple::new(
                Term::typed(1, b"urn:item:1".to_vec()),
                Term::typed(2, b"data".to_vec()),
                Term::typed(3, payload.clone()),
            )],
        );
        let signed = record.sign("ns/test", "alice", &key).unwrap();
        let bytes = signed.envelope.canonical_bytes().unwrap();
        let event_id = *blake3::hash(&bytes).as_bytes();

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph_bytes, &bytes), Ok(()));

        let mut bad_event = event_id;
        bad_event[flip_idx] ^= 0x01;
        prop_assert_eq!(
            check_join(&bad_event, &vk, &graph_bytes, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );

        let mut bad_graph = graph_bytes;
        bad_graph[flip_idx] ^= 0x01;
        prop_assert_eq!(
            check_join(&event_id, &vk, &bad_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );

        let mut bad_vk = vk;
        bad_vk[flip_idx] ^= 0x01;
        prop_assert_eq!(
            check_join(&event_id, &bad_vk, &graph_bytes, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );

        // Plain non-envelope body addressed by its own BLAKE3 digest claims the join
        // and is refused with BodyNotEnvelope.
        let mut raw = b"plain-not-envelope:".to_vec();
        raw.extend_from_slice(&payload);
        let raw_id = *blake3::hash(&raw).as_bytes();
        prop_assert!(is_joined_record(&raw_id, &raw));
        prop_assert_eq!(
            check_join(&raw_id, &vk, &graph_bytes, &raw),
            Err(JoinRefusal::BodyNotEnvelope)
        );
    }
}
