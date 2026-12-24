//! Cross-module property-based tests for federation slices B06
//! (`b06_rejection_events`), B07 (`b07_conflict_report`), and B09
//! (`b09_anti_entropy`).
//!
//! Producer run: 20261222-220624 (model: Gemini, UTC: 2026-12-22T22:06:24Z,
//! seed: Gemini|2026-12-22T22:06:24Z|2026-12-22T16:06:24-06:00).

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b06_rejection_events::{
    GENESIS, KeyStatus, ObservedGate, REASON_CLASSES, RejectionEvent, RejectionExporter,
    Visibility, policy_digest as b06_policy_digest,
};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, IngestError, IngestOutcome, ReportStatus, RetentionPolicy, VersionHeader,
    conflict_key, policy_digest as b07_policy_digest,
};
use id_sync::federation::slices::b08_sync_scope::SyncScopeConfig;
use id_sync::federation::slices::b09_anti_entropy::{
    Replica, divergence, object_digest, reconcile,
};
use id_sync::federation::slices::b32_ingest_gate::{
    EventId, FreshnessWindow, IngressPath, LogicalTime, RejectReason, SignerAuthorization,
    sign_envelope,
};
use proptest::prelude::*;

struct VecExporter {
    captured: Rc<RefCell<Vec<RejectionEvent>>>,
}

impl RejectionExporter for VecExporter {
    fn export(&mut self, event: &RejectionEvent) {
        self.captured.borrow_mut().push(event.clone());
    }
}

fn signer_auth(identity: &str, key: &SigningKey, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn id_from_byte(tag: u8, salt: u8) -> EventId {
    let mut out = [0u8; 32];
    out[0] = tag;
    out[1] = salt;
    out
}

fn ingress_path_strategy() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b06_policy_digest_order_independent_and_rejection_chain_verifies(
        seed_a in 1u8..=120,
        seed_b in 121u8..=250,
        max_age in 10u64..=1000,
        max_future_skew in 0u64..=100,
        retain_for in 10u64..=5000,
        paths in prop::collection::vec(ingress_path_strategy(), 1..=8),
        kinds in prop::collection::vec(0u8..4, 1..=8),
    ) {
        let key_a = SigningKey::from_bytes(&[seed_a; 32]);
        let key_b = SigningKey::from_bytes(&[seed_b; 32]);
        let key_unknown = SigningKey::from_bytes(&[seed_a.wrapping_add(seed_b); 32]);

        let auth_a = signer_auth("alice", &key_a, &["team/alpha"]);
        let auth_b = signer_auth("bob", &key_b, &["team/alpha", "team/beta"]);
        let freshness = FreshnessWindow { max_age, max_future_skew };
        let retention = RetentionPolicy { retain_for };

        let d1 = b06_policy_digest(&[auth_a.clone(), auth_b.clone()], freshness);
        let d2 = b06_policy_digest(&[auth_b.clone(), auth_a.clone()], freshness);
        prop_assert_eq!(d1, d2);

        let b07_d1 = b07_policy_digest(&[auth_a.clone(), auth_b.clone()], freshness, retention);
        let b07_d2 = b07_policy_digest(&[auth_b.clone(), auth_a.clone()], freshness, retention);
        prop_assert_eq!(b07_d1, b07_d2);

        let mut gate = ObservedGate::new(vec![auth_a, auth_b], freshness);
        prop_assert_eq!(gate.policy_digest(), d1);
        prop_assert_eq!(gate.log().head(), GENESIS);
        prop_assert!(!gate.export_enabled());

        let captured = Rc::new(RefCell::new(Vec::new()));
        gate.enable_export(Box::new(VecExporter {
            captured: Rc::clone(&captured),
        }));
        prop_assert!(gate.export_enabled());

        let now: LogicalTime = max_age.saturating_add(500);
        let steps = paths.len().min(kinds.len());

        for idx in 0..steps {
            let path = paths[idx];
            let kind = kinds[idx];
            let ev_id = id_from_byte(0xA0, idx as u8);
            let mut env = match kind {
                0 => {
                    // Unsigned
                    let mut e = sign_envelope(&key_a, "alice", "team/alpha", b"payload", ev_id, now);
                    e.signature = None;
                    e
                }
                1 => {
                    // Unknown signer key
                    sign_envelope(&key_unknown, "mallory", "team/alpha", b"payload", ev_id, now)
                }
                2 => {
                    // Unauthorized scope for alice
                    sign_envelope(&key_a, "alice", "team/beta", b"payload", ev_id, now)
                }
                _ => {
                    // Stale envelope
                    let stale_at = now.saturating_sub(max_age).saturating_sub(1);
                    sign_envelope(&key_a, "alice", "team/alpha", b"payload", ev_id, stale_at)
                }
            };
            // Ensure unknown key is genuinely distinct from key_a and key_b
            if kind == 1
                && (env.verifying_key == key_a.verifying_key().to_bytes()
                    || env.verifying_key == key_b.verifying_key().to_bytes())
            {
                env.signature = None;
            }
            let res = gate.admit(path, &env, now);
            prop_assert!(res.is_err());
        }

        prop_assert_eq!(gate.log().len(), steps);
        prop_assert_eq!(gate.log().verify_chain(), Ok(()));
        prop_assert_eq!(captured.borrow().len(), steps);

        let counts = gate.log().counts();
        prop_assert_eq!(counts.len(), REASON_CLASSES.len());
        let total_counted: u64 = counts.values().copied().sum();
        prop_assert_eq!(total_counted, steps as u64);

        for ev in gate.log().events() {
            prop_assert_eq!(ev.visibility, Visibility::LocalOnly);
            prop_assert_eq!(ev.policy_digest, d1);
            if ev.verifying_key == key_a.verifying_key().to_bytes() {
                prop_assert_eq!(&ev.key_status, &KeyStatus::BoundTo("alice".to_owned()));
            }
        }

        // Disabling export keeps recording locally without invoking exporter.
        let prev_exported = captured.borrow().len();
        let _ = gate.disable_export();
        prop_assert!(!gate.export_enabled());
        let mut unsigned_env = sign_envelope(&key_a, "alice", "team/alpha", b"tail", id_from_byte(0xFF, 1), now);
        unsigned_env.signature = None;
        let res = gate.admit(IngressPath::Remote, &unsigned_env, now);
        prop_assert_eq!(res, Err(RejectReason::Unsigned));
        prop_assert_eq!(gate.log().len(), steps + 1);
        prop_assert_eq!(gate.log().verify_chain(), Ok(()));
        prop_assert_eq!(captured.borrow().len(), prev_exported);
    }

    #[test]
    fn b07_version_header_roundtrip_and_conflict_key_order_independent(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..=6),
        body in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded);
        let expected_parents: Vec<EventId> = parents
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        prop_assert_eq!(
            decoded,
            Some(VersionHeader {
                object_id,
                resolves,
                parents: expected_parents.clone(),
                body: body.clone(),
            })
        );

        // Corrupting the domain prefix fails decoding. The format ends with
        // the raw body (no length prefix), so dropping the last byte only
        // shortens a non-empty body; it fails closed (None) only when the
        // body is empty and the cut reaches a fixed field.
        let mut bad_domain = encoded.clone();
        bad_domain[0] ^= 0xFF;
        prop_assert_eq!(VersionHeader::decode(&bad_domain), None);
        if !encoded.is_empty() {
            if body.is_empty() {
                prop_assert_eq!(VersionHeader::decode(&encoded[..encoded.len() - 1]), None);
            } else {
                let mut shortened_body = body.clone();
                shortened_body.pop();
                prop_assert_eq!(
                    VersionHeader::decode(&encoded[..encoded.len() - 1]),
                    Some(VersionHeader {
                        object_id,
                        resolves,
                        parents: expected_parents,
                        body: shortened_body,
                    })
                );
            }
        }

        // Conflict key is order- and duplicate-independent.
        let mut reversed = parents.clone();
        reversed.reverse();
        let mut duplicated = parents.clone();
        duplicated.extend_from_slice(&parents);
        prop_assert_eq!(conflict_key(&parents), conflict_key(&reversed));
        prop_assert_eq!(conflict_key(&parents), conflict_key(&duplicated));
    }

    #[test]
    fn b07_concurrent_branches_report_first_and_merge_resolves_cleanly(
        object_id in any::<[u8; 32]>(),
        body0 in prop::collection::vec(any::<u8>(), 0..=32),
        body1 in prop::collection::vec(any::<u8>(), 0..=32),
        body2 in prop::collection::vec(any::<u8>(), 0..=32),
        body_merge in prop::collection::vec(any::<u8>(), 0..=32),
        flip_order in any::<bool>(),
        retain_for in 5u64..=200,
    ) {
        let key_a = SigningKey::from_bytes(&[11u8; 32]);
        let key_b = SigningKey::from_bytes(&[22u8; 32]);
        let signers = vec![
            signer_auth("alice", &key_a, &["team/sync"]),
            signer_auth("bob", &key_b, &["team/sync"]),
        ];
        let freshness = FreshnessWindow {
            max_age: 1000,
            max_future_skew: 100,
        };
        let retention = RetentionPolicy { retain_for };
        let mut store = ConflictStore::new(signers, freshness, retention);

        let now = 500u64;
        let v0_id = id_from_byte(1, 0);
        let v1_id = id_from_byte(2, 1);
        let v2_id = id_from_byte(3, 2);
        let bad_merge_id = id_from_byte(4, 3);
        let merge_id = id_from_byte(5, 4);

        let h0 = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![],
            body: body0,
        };
        let e0 = sign_envelope(&key_a, "alice", "team/sync", &h0.encode(), v0_id, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e0, "alice", now),
            Ok(IngestOutcome::Applied)
        );

        let h1 = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![v0_id],
            body: body1,
        };
        let h2 = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![v0_id],
            body: body2,
        };
        let e1 = sign_envelope(&key_a, "alice", "team/sync", &h1.encode(), v1_id, now + 1);
        let e2 = sign_envelope(&key_b, "bob", "team/sync", &h2.encode(), v2_id, now + 1);

        let (first, second) = if flip_order { (&e2, &e1) } else { (&e1, &e2) };
        prop_assert_eq!(
            store.ingest(IngressPath::Internal, first, "peer-1", now + 2),
            Ok(IngestOutcome::Applied)
        );
        let conflict_res = store.ingest(IngressPath::Internal, second, "peer-2", now + 2);
        let report_id = match conflict_res {
            Ok(IngestOutcome::Conflict(rid)) => rid,
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected IngestOutcome::Conflict, got {other:?}"
                )));
            }
        };

        prop_assert_eq!(store.open_report(&object_id), Some(report_id));
        prop_assert_eq!(store.heads(&object_id), vec![v1_id, v2_id]);

        let Some(stored) = store.report(&report_id).cloned() else {
            return Err(TestCaseError::fail("missing stored conflict report"));
        };
        prop_assert_eq!(stored.status, ReportStatus::Open);
        prop_assert_eq!(stored.report.base.clone(), vec![v0_id]);
        let expected_key = stored.report.conflict_key();
        prop_assert_eq!(expected_key, conflict_key(&[v1_id, v2_id]));

        // Open report must never be expired even far in the future.
        prop_assert_eq!(store.expire(now + retain_for + 10_000), 0);
        prop_assert!(store.report(&report_id).is_some());

        // Silent merge (no conflict key) must be refused.
        let silent_merge = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![v1_id, v2_id],
            body: body_merge.clone(),
        };
        let e_bad = sign_envelope(
            &key_a,
            "alice",
            "team/sync",
            &silent_merge.encode(),
            bad_merge_id,
            now + 3,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_bad, "alice", now + 3),
            Err(IngestError::ResolutionRequired { key: expected_key })
        );

        // Explicit signed resolution collapses heads and closes the report.
        let explicit_merge = VersionHeader {
            object_id,
            resolves: Some(expected_key),
            parents: vec![v1_id, v2_id],
            body: body_merge,
        };
        let e_merge = sign_envelope(
            &key_a,
            "alice",
            "team/sync",
            &explicit_merge.encode(),
            merge_id,
            now + 4,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_merge, "alice", now + 4),
            Ok(IngestOutcome::Resolved(report_id))
        );
        prop_assert_eq!(store.open_report(&object_id), None);
        prop_assert_eq!(store.heads(&object_id), vec![merge_id]);

        let Some(closed) = store.report(&report_id) else {
            return Err(TestCaseError::fail("closed report missing before expiry"));
        };
        prop_assert_eq!(
            closed.status,
            ReportStatus::Resolved {
                by: merge_id,
                at: now + 4
            }
        );

        // Closed report expires at expires_at.
        let expires_at = closed.report.expires_at;
        prop_assert_eq!(store.expire(expires_at.saturating_sub(1)), 0);
        prop_assert_eq!(store.expire(expires_at), 1);
        prop_assert!(store.report(&report_id).is_none());
    }

    #[test]
    fn b09_reconcile_converges_and_withholds_out_of_scope_versions(
        shared_obj in any::<[u8; 32]>(),
        local_only_obj in any::<[u8; 32]>(),
        body_a in prop::collection::vec(any::<u8>(), 0..=32),
        body_b in prop::collection::vec(any::<u8>(), 0..=32),
        body_other in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        prop_assume!(shared_obj != local_only_obj);

        let key_a = SigningKey::from_bytes(&[33u8; 32]);
        let key_b = SigningKey::from_bytes(&[44u8; 32]);
        let signers = vec![
            signer_auth("alice", &key_a, &["team/sync", "team/private"]),
            signer_auth("bob", &key_b, &["team/sync"]),
        ];
        let freshness = FreshnessWindow {
            max_age: 1000,
            max_future_skew: 100,
        };
        let retention = RetentionPolicy { retain_for: 100 };

        let mut r1 = Replica::new(
            "replica-a",
            "corp.internal",
            ConflictStore::new(signers.clone(), freshness, retention),
        );
        let mut r2 = Replica::new(
            "replica-b",
            "corp.internal",
            ConflictStore::new(signers, freshness, retention),
        );

        let now = 200u64;
        let ev_a_shared = id_from_byte(0x10, 1);
        let ev_b_shared = id_from_byte(0x20, 2);
        let ev_a_private = id_from_byte(0x30, 3);

        let env_a = sign_envelope(
            &key_a,
            "alice",
            "team/sync",
            &VersionHeader {
                object_id: shared_obj,
                resolves: None,
                parents: vec![],
                body: body_a,
            }
            .encode(),
            ev_a_shared,
            now,
        );
        let env_b = sign_envelope(
            &key_b,
            "bob",
            "team/sync",
            &VersionHeader {
                object_id: shared_obj,
                resolves: None,
                parents: vec![],
                body: body_b,
            }
            .encode(),
            ev_b_shared,
            now,
        );
        let env_priv = sign_envelope(
            &key_a,
            "alice",
            "team/private",
            &VersionHeader {
                object_id: local_only_obj,
                resolves: None,
                parents: vec![],
                body: body_other,
            }
            .encode(),
            ev_a_private,
            now,
        );

        prop_assert!(r1.produce(&env_a, now).is_ok());
        prop_assert!(r1.produce(&env_priv, now).is_ok());
        prop_assert!(r2.produce(&env_b, now).is_ok());

        // Divergence is antisymmetric before reconciliation.
        let div_12 = divergence(&r1.inventory(), &r2.inventory());
        let div_21 = divergence(&r2.inventory(), &r1.inventory());
        prop_assert_eq!(div_12.len(), div_21.len());
        for (d12, d21) in div_12.iter().zip(div_21.iter()) {
            prop_assert_eq!(d12.object_id, d21.object_id);
            prop_assert_eq!(&d12.missing_local, &d21.missing_remote);
            prop_assert_eq!(&d12.missing_remote, &d21.missing_local);
        }

        let cfg = SyncScopeConfig::new("team/sync", "corp.internal");
        let ex1 = reconcile(&mut r1, &mut r2, &cfg, now + 1);
        prop_assert!(!ex1.is_quiet());
        prop_assert_eq!(ex1.forward.offer.send, vec![ev_a_shared]);
        prop_assert_eq!(ex1.backward.offer.send, vec![ev_b_shared]);
        // Out-of-scope private version must be withheld, never sent.
        prop_assert_eq!(ex1.forward.offer.withheld.len(), 1);
        prop_assert_eq!(ex1.forward.offer.withheld[0].0, ev_a_private);
        prop_assert!(!r2.inventory().contains(&ev_a_private));

        // Shared object converged to the exact same version set and digest on both replicas,
        // and both replicas created an open conflict report for the two concurrent roots.
        let v1 = r1.inventory().versions(&shared_obj).cloned().unwrap_or_default();
        let v2 = r2.inventory().versions(&shared_obj).cloned().unwrap_or_default();
        prop_assert_eq!(&v1, &v2);
        prop_assert_eq!(
            object_digest(&shared_obj, &v1),
            object_digest(&shared_obj, &v2)
        );
        prop_assert!(r1.store().open_report(&shared_obj).is_some());
        prop_assert!(r2.store().open_report(&shared_obj).is_some());

        // Second reconciliation round sends nothing (quiet).
        let ex2 = reconcile(&mut r1, &mut r2, &cfg, now + 2);
        prop_assert!(ex2.is_quiet());
    }
}
