#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived test tables for `id_core::jini_lease` signed tokens,
//! cancellation records, renewal delegation chains, and `LeaseMap` lifecycle.
//!
//! Refs #20793, #20785.

use ed25519_dalek::SigningKey;
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseCancelled, LeaseCancelledRecord, LeaseDomain, LeaseError, LeaseId,
    LeaseLifecycleState, LeaseMap, LeaseNegotiationPolicy, LeaseRenewalDelegate,
    LeaseRenewalDelegateSpec, LeaseRequest, LeaseToken, RenewBatchRequest, RenewEntryRequest,
    RenewOutcome, RenewalAuthority, negotiate_lease_at_epoch, scope_digest_for,
};

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_request(
    issuer_pk: &[u8; 32],
    holder_pk: [u8; 32],
    nonce: u64,
    renewable: bool,
    renewer_delegate_pk: Option<[u8; 32]>,
) -> LeaseRequest {
    let resource_id = format!("res/item-{nonce}");
    let scope_id = format!("scope/op-{nonce}");
    let lease_id =
        LeaseId::derive_deterministic(issuer_pk, LeaseDomain::WorldSession, &resource_id, nonce);
    let scope_digest = scope_digest_for(LeaseDomain::WorldSession, &resource_id, &scope_id, b"v1");
    LeaseRequest {
        lease_id,
        domain: LeaseDomain::WorldSession,
        resource_id,
        scope_id,
        scope_digest,
        holder_pk,
        requested_ttl_ms: 20_000,
        renewable,
        renewer_delegate_pk,
    }
}

fn renewable_policy(allow_delegated_renewal: bool) -> LeaseNegotiationPolicy {
    LeaseNegotiationPolicy {
        max_ttl_ms: 30_000,
        max_renew_ttl_ms: 20_000,
        allow_renewal: true,
        allow_delegated_renewal,
        rtt_safety_margin_ms: 0,
    }
}

#[test]
fn lease_token_sign_verify_cbor_and_tamper_table() {
    let issuer_key = key_from_seed(41);
    let other_key = key_from_seed(42);
    let holder_key = key_from_seed(43);

    let issuer_pk = issuer_key.verifying_key().to_bytes();
    let other_pk = other_key.verifying_key().to_bytes();
    let holder_pk = holder_key.verifying_key().to_bytes();

    let req = make_request(&issuer_pk, holder_pk, 1, true, None);
    let grant = negotiate_lease_at_epoch(&req, issuer_pk, 1, renewable_policy(false)).unwrap();

    assert!(matches!(
        LeaseToken::sign(grant.clone(), &other_key),
        Err(LeaseError::SigningKeyMismatch)
    ));

    let token = LeaseToken::sign(grant.clone(), &issuer_key).unwrap();
    assert!(token.verify().is_ok());
    assert!(token.verify_from_issuer(&issuer_pk).is_ok());
    assert!(matches!(
        token.verify_from_issuer(&other_pk),
        Err(LeaseError::IssuerMismatch)
    ));

    assert_eq!(token.lease_id(), grant.lease_id);
    assert_eq!(token.domain(), LeaseDomain::WorldSession);
    assert_eq!(token.issuer_pk(), &issuer_pk);
    assert_eq!(token.holder_pk(), &holder_pk);
    assert_eq!(token.scope_digest(), &grant.scope_digest);
    assert_eq!(token.epoch(), 1);
    assert_eq!(token.granted_ttl_ms(), 20_000);
    assert!(token.renewable());
    assert_eq!(token.max_renew_ttl_ms(), 20_000);
    assert_eq!(token.renewer_delegate_pk(), None);

    let win = token.anchor_local(5_000).unwrap();
    assert_eq!(win.deadline_mono_ms(), 25_000);

    let digest_a = token.token_digest().unwrap();
    let digest_b = token.token_digest().unwrap();
    assert_eq!(digest_a, digest_b);

    let cbor = token.to_canonical_cbor().unwrap();
    assert_eq!(LeaseToken::decode_canonical(&cbor).unwrap(), token);
    assert_eq!(LeaseToken::decode_and_verify(&cbor).unwrap(), token);

    let mut tampered = token;
    tampered.signature[0] ^= 0xFF;
    assert!(matches!(
        tampered.verify(),
        Err(LeaseError::InvalidSignature)
    ));
}

#[test]
fn lease_cancelled_sign_verify_and_mismatch_table() {
    let issuer_key = key_from_seed(51);
    let holder_key = key_from_seed(52);
    let issuer_pk = issuer_key.verifying_key().to_bytes();
    let holder_pk = holder_key.verifying_key().to_bytes();

    let req = make_request(&issuer_pk, holder_pk, 2, true, None);
    let grant = negotiate_lease_at_epoch(&req, issuer_pk, 3, renewable_policy(false)).unwrap();
    let token = LeaseToken::sign(grant.clone(), &issuer_key).unwrap();

    let rec = LeaseCancelledRecord {
        version: LEASE_WIRE_VERSION,
        lease_id: grant.lease_id,
        domain: grant.domain,
        resource_id: grant.resource_id.clone(),
        issuer_pk,
        holder_pk,
        cancelled_by_pk: holder_pk,
        final_epoch: 3,
        reason: Some("holder shutdown".to_owned()),
    };
    let cancelled = LeaseCancelled::sign(rec, &holder_key).unwrap();
    assert!(cancelled.verify().is_ok());
    assert!(cancelled.verify_for_lease(&token).is_ok());

    let cbor = cancelled.to_canonical_cbor().unwrap();
    assert_eq!(LeaseCancelled::decode_canonical(&cbor).unwrap(), cancelled);
    assert_eq!(LeaseCancelled::decode_and_verify(&cbor).unwrap(), cancelled);
    assert_eq!(
        cancelled.cancel_digest().unwrap(),
        cancelled.cancel_digest().unwrap()
    );

    let other_req = make_request(&issuer_pk, holder_pk, 99, true, None);
    let other_grant =
        negotiate_lease_at_epoch(&other_req, issuer_pk, 1, renewable_policy(false)).unwrap();
    let other_token = LeaseToken::sign(other_grant, &issuer_key).unwrap();
    assert!(matches!(
        cancelled.verify_for_lease(&other_token),
        Err(LeaseError::CancelMismatch { .. })
    ));
}

#[test]
fn renewal_delegate_attenuation_chain_and_privilege_separation() {
    let issuer_key = key_from_seed(61);
    let holder_key = key_from_seed(62);
    let relay1_key = key_from_seed(63);
    let relay2_key = key_from_seed(64);
    let relay3_key = key_from_seed(65);

    let issuer_pk = issuer_key.verifying_key().to_bytes();
    let holder_pk = holder_key.verifying_key().to_bytes();
    let relay1_pk = relay1_key.verifying_key().to_bytes();
    let relay2_pk = relay2_key.verifying_key().to_bytes();
    let relay3_pk = relay3_key.verifying_key().to_bytes();

    let req = make_request(&issuer_pk, holder_pk, 3, true, Some(relay1_pk));
    let grant = negotiate_lease_at_epoch(&req, issuer_pk, 1, renewable_policy(true)).unwrap();
    let token = LeaseToken::sign(grant, &issuer_key).unwrap();

    let root =
        LeaseRenewalDelegate::sign_root(&token, relay1_pk, 15_000, 60_000, &holder_key).unwrap();
    assert!(!root.capabilities_exercisable());
    assert!(root.verify().is_ok());

    let cbor = root.to_canonical_cbor().unwrap();
    assert_eq!(LeaseRenewalDelegate::decode_canonical(&cbor).unwrap(), root);
    assert_eq!(
        LeaseRenewalDelegate::decode_and_verify(&cbor).unwrap(),
        root
    );
    assert_eq!(
        root.delegate_digest().unwrap(),
        root.delegate_digest().unwrap()
    );

    assert!(matches!(
        root.attenuate(relay2_pk, 16_000, 50_000, 4, &relay1_key),
        Err(LeaseError::DelegateWidening {
            field: "max_renew_ttl_ms",
            ..
        })
    ));
    assert!(matches!(
        root.attenuate(relay2_pk, 10_000, 70_000, 4, &relay1_key),
        Err(LeaseError::DelegateWidening {
            field: "delegate_ttl_ms",
            ..
        })
    ));

    let child = root
        .attenuate(relay2_pk, 10_000, 40_000, 2, &relay1_key)
        .unwrap();
    assert!(child.verify().is_ok());
    assert!(matches!(
        child.attenuate(relay3_pk, 5_000, 20_000, 2, &relay2_key),
        Err(LeaseError::DelegationDepthExceeded {
            depth: 3,
            max_depth: 2
        })
    ));

    assert!(matches!(
        LeaseRenewalDelegate::verify_chain(&[], &token, 4),
        Err(LeaseError::EmptyDelegationChain)
    ));
    let chain = [root.clone(), child];
    let leaf = LeaseRenewalDelegate::verify_chain(&chain, &token, 4).unwrap();
    assert_eq!(leaf.spec.delegate_pk, relay2_pk);
    assert_eq!(leaf.spec.delegation_depth, 2);

    let bad_spec = LeaseRenewalDelegateSpec {
        capabilities_exercisable: true,
        ..root.spec
    };
    assert!(matches!(
        bad_spec.validate(),
        Err(LeaseError::DelegateCannotExerciseCapabilities)
    ));
}

#[test]
fn lease_map_issue_renew_delegate_expire_and_cancel_lifecycle() {
    let issuer_key = key_from_seed(71);
    let holder_key = key_from_seed(72);
    let relay_key = key_from_seed(73);
    let stranger_key = key_from_seed(74);

    let issuer_pk = issuer_key.verifying_key().to_bytes();
    let holder_pk = holder_key.verifying_key().to_bytes();
    let relay_pk = relay_key.verifying_key().to_bytes();
    let stranger_pk = stranger_key.verifying_key().to_bytes();

    let mut map = LeaseMap::new(issuer_pk).unwrap();
    assert_eq!(map.issuer_pk(), issuer_pk);
    assert!(map.is_empty());
    assert_eq!(map.len(), 0);

    let req1 = make_request(&issuer_pk, holder_pk, 10, true, Some(relay_pk));
    let (tok1, win1) = map
        .issue(&req1, renewable_policy(true), 4, 1_000, &issuer_key)
        .unwrap();
    assert_eq!(map.len(), 1);
    assert!(!map.is_empty());
    assert_eq!(win1.deadline_mono_ms(), 21_000);
    assert!(map.is_active(tok1.lease_id(), 1_000));
    assert!(map.check_access(tok1.lease_id(), 1, 10_000).is_ok());
    assert_eq!(map.active_fence(tok1.lease_id()).unwrap().active_epoch(), 1);
    assert_eq!(map.get_token(tok1.lease_id()).unwrap(), &tok1);

    let snap = map.status(tok1.lease_id(), 11_000).unwrap();
    assert_eq!(snap.state, LeaseLifecycleState::Active);
    assert_eq!(snap.active_epoch, 1);
    assert_eq!(snap.remaining_ms, 10_000);

    let dup_batch = RenewBatchRequest {
        entries: vec![
            RenewEntryRequest {
                lease_id: tok1.lease_id(),
                requested_ttl_ms: 5_000,
                authority: RenewalAuthority::Direct {
                    requester_pk: holder_pk,
                },
            },
            RenewEntryRequest {
                lease_id: tok1.lease_id(),
                requested_ttl_ms: 5_000,
                authority: RenewalAuthority::Direct {
                    requester_pk: holder_pk,
                },
            },
        ],
    };
    // On main a duplicate inside a batch is a per-entry Rejected
    // outcome, not a batch-level Err (jini_lease/map.rs renew_batch).
    let dup_resp = map.renew_batch(&dup_batch, 5_000, &issuer_key).unwrap();
    assert!(matches!(
        dup_resp.outcomes.first(),
        Some(RenewOutcome::Renewed { .. })
    ));
    assert!(matches!(
        dup_resp.outcomes.get(1),
        Some(RenewOutcome::Rejected {
            error: LeaseError::DuplicateLeaseInBatch { .. },
            ..
        })
    ));

    let unauth_batch = RenewBatchRequest {
        entries: vec![RenewEntryRequest {
            lease_id: tok1.lease_id(),
            requested_ttl_ms: 10_000,
            authority: RenewalAuthority::Direct {
                requester_pk: stranger_pk,
            },
        }],
    };
    let unauth_resp = map.renew_batch(&unauth_batch, 5_000, &issuer_key).unwrap();
    assert!(matches!(
        unauth_resp.outcomes.as_slice(),
        [RenewOutcome::Rejected {
            error: LeaseError::UnauthorizedRenewal { .. },
            ..
        }]
    ));

    let root_del =
        LeaseRenewalDelegate::sign_root(&tok1, relay_pk, 12_000, 60_000, &holder_key).unwrap();
    let del_digest = map
        .register_delegate(std::slice::from_ref(&root_del), 5_000)
        .unwrap();
    assert_eq!(del_digest, root_del.delegate_digest().unwrap());

    let delegated_batch = RenewBatchRequest {
        entries: vec![RenewEntryRequest {
            lease_id: tok1.lease_id(),
            requested_ttl_ms: 15_000,
            authority: RenewalAuthority::Delegated {
                requester_pk: relay_pk,
                chain: vec![root_del],
            },
        }],
    };
    // On main the duplicate batch's first entry DID renew (epoch 2,
    // deadline 10_000), so the delegated renewal runs at 9_000 while
    // the lease is live and becomes epoch 3.
    let del_resp = map
        .renew_batch(&delegated_batch, 9_000, &issuer_key)
        .unwrap();
    match &del_resp.outcomes[0] {
        RenewOutcome::Renewed {
            lease_id,
            token,
            window,
        } => {
            assert_eq!(*lease_id, tok1.lease_id());
            assert_eq!(token.epoch(), 3);
            assert_eq!(token.granted_ttl_ms(), 12_000);
            assert_eq!(window.deadline_mono_ms(), 21_000);
        }
        RenewOutcome::Rejected { error, .. } => panic!("expected delegated renewal, got {error}"),
    }

    assert!(matches!(
        map.check_access(tok1.lease_id(), 1, 12_000),
        Err(LeaseError::StaleEpoch {
            presented: 1,
            active: 3
        })
    ));
    assert!(map.check_access(tok1.lease_id(), 3, 12_000).is_ok());

    let cancel_rec = map
        .cancel(
            tok1.lease_id(),
            issuer_pk,
            Some("done".to_owned()),
            &issuer_key,
        )
        .unwrap();
    assert!(cancel_rec.verify().is_ok());
    assert!(!map.is_active(tok1.lease_id(), 12_000));
    assert!(matches!(
        map.check_access(tok1.lease_id(), 2, 12_000),
        Err(LeaseError::LeaseAlreadyCancelled { .. })
    ));
    assert!(matches!(
        map.status(tok1.lease_id(), 12_000).unwrap().state,
        LeaseLifecycleState::Cancelled { .. }
    ));

    let req2 = make_request(&issuer_pk, holder_pk, 11, false, None);
    let (tok2, _) = map
        .issue(&req2, renewable_policy(false), 0, 1_000, &issuer_key)
        .unwrap();
    let expired_ids = map.mark_expired(25_000);
    assert_eq!(expired_ids, vec![tok2.lease_id()]);
    assert!(matches!(
        map.status(tok2.lease_id(), 25_000).unwrap().state,
        LeaseLifecycleState::Expired { final_epoch: 1 }
    ));

    let req3 = make_request(&issuer_pk, holder_pk, 12, false, None);
    let (tok3, _) = map
        .issue(&req3, renewable_policy(false), 0, 26_000, &issuer_key)
        .unwrap();
    let cancel_outcomes = map
        .cancel_all(
            &[tok3.lease_id()],
            issuer_pk,
            Some("batch stop"),
            &issuer_key,
        )
        .unwrap();
    assert_eq!(cancel_outcomes.len(), 1);
    assert!(cancel_outcomes[0].1.is_ok());
}
