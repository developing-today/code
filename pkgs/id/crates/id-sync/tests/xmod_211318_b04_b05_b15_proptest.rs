//! Cross-module property-based tests for federation slices
//! `b04_signature_suites`, `b05_signer_binding`, and `b15_peer_priority`.
//!
//! Run tag: 20261222-211318 (Rank 1, hash prefix 6209d8f8ed06).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    ED25519_SIGNATURE_LEN, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1, SuiteError,
    SuiteRegistry, signing_preimage,
};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, key_fingerprint, legacy_preimage_v1,
    verify_bound_signature, verify_signature_presence,
};
use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, Source, StopReason,
    plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};
use proptest::prelude::*;

fn build_signed_b04_envelope(
    signing_key: &SigningKey,
    suite_id: u64,
    key_id: &str,
    event_id: &[u8],
    object_id: &[u8],
    payload_digest: &[u8],
    payload_len: u64,
    issued_at: u64,
    scope: &str,
    sig_override: Option<Vec<u8>>,
) -> Result<Vec<u8>, id_core::canonical_cbor::CborError> {
    let mut body_entries = vec![
        (
            Value::Text("event_id".to_owned()),
            Value::Bytes(event_id.to_vec()),
        ),
        (Value::Text("issued_at".to_owned()), Value::UInt(issued_at)),
        (
            Value::Text("key_id".to_owned()),
            Value::Text(key_id.to_owned()),
        ),
        (
            Value::Text("object_id".to_owned()),
            Value::Bytes(object_id.to_vec()),
        ),
        (
            Value::Text("payload_digest".to_owned()),
            Value::Bytes(payload_digest.to_vec()),
        ),
        (
            Value::Text("payload_len".to_owned()),
            Value::UInt(payload_len),
        ),
        (
            Value::Text("scope".to_owned()),
            Value::Text(scope.to_owned()),
        ),
        (Value::Text("suite".to_owned()), Value::UInt(suite_id)),
    ];
    let body_value = Value::Map(body_entries.clone());
    let body_bytes = encode_canonical(&body_value)?;
    let sig_bytes = match sig_override {
        Some(custom) => custom,
        None => {
            let preimage = signing_preimage(&body_bytes);
            signing_key.sign(&preimage).to_bytes().to_vec()
        }
    };
    body_entries.push((Value::Text("signature".to_owned()), Value::Bytes(sig_bytes)));
    encode_canonical(&Value::Map(body_entries))
}

fn make_policy(
    peer_id: &str,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations: BTreeSet::new(),
        relay_granted: false,
        scope: "test-scope".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #[test]
    fn prop_b04_signing_preimage_prefix_and_injectivity(
        body_a in proptest::collection::vec(any::<u8>(), 0..128),
        body_b in proptest::collection::vec(any::<u8>(), 0..128),
    ) {
        let pre_a = signing_preimage(&body_a);
        let pre_b = signing_preimage(&body_b);
        prop_assert!(pre_a.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert_eq!(pre_a[SIGNATURE_DOMAIN_PREFIX.len()], 0u8);
        prop_assert_eq!(&pre_a[SIGNATURE_DOMAIN_PREFIX.len() + 1..], body_a.as_slice());
        prop_assert_eq!(pre_a == pre_b, body_a == body_b);
    }

    #[test]
    fn prop_b04_suite_registry_verify_roundtrip_and_fail_closed(
        seed in any::<[u8; 32]>(),
        event_id in proptest::collection::vec(any::<u8>(), 1..33),
        object_id in proptest::collection::vec(any::<u8>(), 1..33),
        payload_digest in proptest::collection::vec(any::<u8>(), 1..33),
        payload_len in any::<u64>(),
        issued_at in any::<u64>(),
        bad_suite in 2u64..1000u64,
        bad_sig_len in (0usize..128usize).prop_filter("not 64", |l| *l != ED25519_SIGNATURE_LEN),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let env = build_signed_b04_envelope(
            &sk,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "key-1",
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            "scope-a",
            None,
        );
        prop_assert!(env.is_ok());
        if let Ok(env_bytes) = env {
            let v1 = SuiteRegistry::v1();
            let verified = v1.verify(&env_bytes, &vk);
            prop_assert!(verified.is_ok());
            if let Ok(v) = verified {
                prop_assert_eq!(v.suite, SUITE_ED25519_DET_CBOR_V1);
                prop_assert_eq!(v.key_id, "key-1");
                prop_assert_eq!(v.event_id, event_id.clone());
                prop_assert_eq!(v.object_id, object_id.clone());
                prop_assert_eq!(v.payload_digest, payload_digest.clone());
                prop_assert_eq!(v.payload_len, payload_len);
                prop_assert_eq!(v.issued_at, issued_at);
                prop_assert_eq!(v.scope, "scope-a");
            }

            // Empty allowlist must fail closed with DisallowedSuite.
            let empty_reg = SuiteRegistry::with_allowlist(&[]);
            prop_assert_eq!(
                empty_reg.verify(&env_bytes, &vk),
                Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
            );
        }

        // Unknown suite fails closed before signature work.
        if let Ok(bad_suite_env) = build_signed_b04_envelope(
            &sk,
            bad_suite,
            "key-1",
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            "scope-a",
            None,
        ) {
            prop_assert_eq!(
                SuiteRegistry::v1().verify(&bad_suite_env, &vk),
                Err(SuiteError::UnknownSuite(bad_suite))
            );
        }

        // Malformed signature length fails with BadSignatureLength.
        if let Ok(bad_len_env) = build_signed_b04_envelope(
            &sk,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "key-1",
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            "scope-a",
            Some(vec![0xAA; bad_sig_len]),
        ) {
            prop_assert_eq!(
                SuiteRegistry::v1().verify(&bad_len_env, &vk),
                Err(SuiteError::BadSignatureLength(bad_sig_len))
            );
        }
    }

    #[test]
    fn prop_b05_binding_registry_impersonation_retirement_and_legacy_preimage(
        seed_a in any::<[u8; 32]>(),
        preimage in proptest::collection::vec(any::<u8>(), 0..96),
        seq in any::<u64>(),
        flip_idx in 0usize..64usize,
    ) {
        let sk_a = SigningKey::from_bytes(&seed_a);
        let vk_a = sk_a.verifying_key().to_bytes();
        let sig_a = sk_a.sign(&preimage).to_bytes();

        // Presence check succeeds even with an empty binding registry.
        prop_assert_eq!(verify_signature_presence(&vk_a, &preimage, &sig_a), Ok(()));

        let mut reg = BindingRegistry::new();
        // Unbound key fails closed with UnboundKey.
        prop_assert_eq!(
            verify_bound_signature(&reg, "alice", &vk_a, &preimage, &sig_a),
            Err(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&vk_a),
            })
        );

        // Bind is idempotent for same (identity, key) and refuses conflicting identity.
        prop_assert_eq!(reg.bind("alice", vk_a), Ok(()));
        prop_assert_eq!(reg.bind("alice", vk_a), Ok(()));
        prop_assert_eq!(reg.bindings().len(), 1);
        prop_assert!(reg.is_bound("alice", &vk_a));
        prop_assert_eq!(
            reg.bind("bob", vk_a),
            Err(BindingError::IdentityMismatch {
                claimed: "bob".to_owned(),
                bound_to: "alice".to_owned(),
                key_fingerprint: key_fingerprint(&vk_a),
            })
        );

        // Bound verification succeeds for alice and rejects bob impersonation.
        let verified = verify_bound_signature(&reg, "alice", &vk_a, &preimage, &sig_a);
        prop_assert!(verified.is_ok());
        if let Ok(v) = verified {
            prop_assert_eq!(v.identity, "alice");
            prop_assert_eq!(v.key_fingerprint, key_fingerprint(&vk_a));
        }
        prop_assert_eq!(
            verify_bound_signature(&reg, "bob", &vk_a, &preimage, &sig_a),
            Err(BindingError::IdentityMismatch {
                claimed: "bob".to_owned(),
                bound_to: "alice".to_owned(),
                key_fingerprint: key_fingerprint(&vk_a),
            })
        );

        // Tampered signature fails with BadSignature.
        let mut bad_sig = sig_a;
        bad_sig[flip_idx] ^= 0x01;
        prop_assert_eq!(
            verify_bound_signature(&reg, "alice", &vk_a, &preimage, &bad_sig),
            Err(BindingError::BadSignature)
        );

        // Retiring alice removes binding and causes subsequent verification to fail closed.
        prop_assert_eq!(reg.retire_identity("alice"), 1);
        prop_assert_eq!(reg.retire_identity("alice"), 0);
        prop_assert!(!reg.is_bound("alice", &vk_a));
        prop_assert_eq!(
            verify_bound_signature(&reg, "alice", &vk_a, &preimage, &sig_a),
            Err(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&vk_a),
            })
        );

        // Legacy v1 preimage omits `after` when empty and is deterministic.
        let empty_body = serde_json::json!({"ok": true});
        let legacy = LegacyBodyV1 {
            author: "alice",
            seq,
            prev: "",
            kind: "note",
            body: &empty_body,
            after: &[],
        };
        let p1 = legacy_preimage_v1(&legacy);
        let p2 = legacy_preimage_v1(&legacy);
        prop_assert!(p1.is_ok() && p2.is_ok());
        if let (Ok(b1), Ok(b2)) = (p1, p2) {
            prop_assert_eq!(&b1, &b2);
            let s = String::from_utf8_lossy(&b1);
            prop_assert!(!s.contains("\"after\""));
        }
    }

    #[test]
    fn prop_b15_plan_gating_ordering_and_advice_invariants(
        priorities in proptest::collection::vec(0u32..50u32, 1..8),
        down_mask in any::<u8>(),
        now in 10u64..1000u64,
    ) {
        let mut remotes = Vec::new();
        let mut policies = BTreeMap::new();
        let mut disabled = BTreeSet::new();
        let mut advice = RoutingAdvice::default();

        for (idx, prio) in priorities.iter().enumerate() {
            let pid = format!("peer-{idx}");
            remotes.push(RemoteEntry {
                peer_id: pid.clone(),
                priority: *prio,
            });
            // Vary policy eligibility deterministically by index.
            match idx % 5 {
                0 => {
                    policies.insert(pid.clone(), make_policy(&pid, PeerClass::FullyTrusted, Some(0), Some(2000)));
                }
                1 => {
                    policies.insert(pid.clone(), make_policy(&pid, PeerClass::AcceptSignedFrom, None, None));
                }
                2 => {
                    policies.insert(pid.clone(), make_policy(&pid, PeerClass::SendOnly, None, None));
                }
                3 => {
                    policies.insert(pid.clone(), make_policy(&pid, PeerClass::FullyTrusted, None, None));
                    disabled.insert(pid.clone());
                }
                _ => {
                    // No policy inserted -> SkipReason::NoPolicy.
                }
            }
            if (down_mask & (1u8 << (idx % 8))) != 0 {
                advice.down.insert(pid);
            }
        }
        // Append a duplicate of peer-0 to verify DuplicateEntry gating.
        remotes.push(RemoteEntry {
            peer_id: "peer-0".to_owned(),
            priority: 0,
        });

        let req_id = RequestId([7u8; 32]);
        let plain = plan(req_id, &remotes, &policies, &disabled, None, now);
        let advised = plan(req_id, &remotes, &policies, &disabled, Some(&advice), now);

        // Advice never adds or removes eligible peers, and skipped list is identical.
        let plain_set: BTreeSet<&String> = plain.order.iter().collect();
        let advised_set: BTreeSet<&String> = advised.order.iter().collect();
        prop_assert_eq!(plain_set, advised_set);
        prop_assert_eq!(plain.skipped.clone(), advised.skipped.clone());
        prop_assert!(plain.skipped.iter().any(|(p, r)| p == "peer-0" && *r == SkipReason::DuplicateEntry));

        // In advised plan, all non-down peers precede all down peers.
        let mut seen_down = false;
        for peer in &advised.order {
            let is_down = advice.down.contains(peer);
            if is_down {
                seen_down = true;
            } else {
                prop_assert!(!seen_down);
            }
        }
    }

    #[test]
    fn prop_b15_search_local_first_dedup_and_stop_reasons(
        r_local in any::<[u8; 32]>(),
        r_remote in any::<[u8; 32]>(),
        deadline in 10u64..100u64,
    ) {
        let mut policies = BTreeMap::new();
        policies.insert(
            "p1".to_owned(),
            make_policy("p1", PeerClass::FullyTrusted, None, None),
        );
        policies.insert(
            "p2".to_owned(),
            make_policy("p2", PeerClass::AcceptSignedFrom, None, None),
        );
        let remotes = vec![
            RemoteEntry { peer_id: "p1".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "p2".to_owned(), priority: 2 },
        ];
        let p = plan(RequestId([1u8; 32]), &remotes, &policies, &BTreeSet::new(), None, 5);
        let mut search = Search::new(p, 2, true, deadline);

        // Consulting remotes before local answer must fail with LocalNotFirst.
        prop_assert_eq!(search.next(5), Err(SearchError::LocalNotFirst));

        let mut local_ids = BTreeSet::new();
        local_ids.insert(r_local);
        prop_assert_eq!(search.record_local(Answer::Found(local_ids)), Ok(()));
        prop_assert_eq!(search.record_local(Answer::NotFound), Err(SearchError::LocalAlreadyAnswered));

        // Next asks p1; answering from p2 must fail with NotAsked.
        prop_assert_eq!(search.next(5), Ok(Next::Ask("p1".to_owned())));
        prop_assert_eq!(search.record_remote("p2", Answer::NotFound), Err(SearchError::NotAsked));

        // Return both r_local (duplicate) and r_remote from p1.
        let mut remote_ids = BTreeSet::new();
        remote_ids.insert(r_local);
        remote_ids.insert(r_remote);
        prop_assert_eq!(search.record_remote("p1", Answer::Found(remote_ids)), Ok(()));

        if r_local != r_remote {
            // Limit of 2 unique results is reached; p2 is never asked.
            prop_assert_eq!(search.next(5), Ok(Next::Stop(StopReason::LimitReached)));
            let out = search.outcome();
            prop_assert_eq!(out.results.len(), 2);
            prop_assert_eq!(out.not_asked, vec!["p2".to_owned()]);
            if let Some(sources) = out.results.get(&r_local) {
                prop_assert!(sources.contains(&Source::Local));
                prop_assert!(sources.contains(&Source::Remote("p1".to_owned())));
            }
        } else {
            // Only 1 unique result so far; at deadline, search stops with Deadline.
            prop_assert_eq!(search.next(deadline), Ok(Next::Stop(StopReason::Deadline)));
            let out = search.outcome();
            prop_assert_eq!(out.results.len(), 1);
            prop_assert_eq!(out.stopped, Some(StopReason::Deadline));
        }
    }
}
