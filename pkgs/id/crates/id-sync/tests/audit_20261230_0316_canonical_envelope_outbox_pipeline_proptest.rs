//! Property-based integration tests for the `canonical_envelope`, `envelope`,
//! and `envelope_outbox` pipeline in `id-sync`.
//!
//! Covers canonical postcard round-trips, capability-chain attenuation and
//! verification, reply-route commitment hashing, carrier floor enforcement,
//! friend-envelope signing/verification, and durable outbox journal state
//! transitions, retry/backoff caps, withdrawal rules, and torn-tail recovery.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION, EnvelopeError,
    EnvelopeFieldsV1, JournalLinkV1, PayloadV1, ReplyRouteV1, check_carrier_floor,
    check_reply_route_floor,
};
use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_outbox::{Finish, MAX_ATTEMPTS, Outbox, Outcome};
use iroh::EndpointId;
use proptest::prelude::*;
use std::fs::OpenOptions;
use std::io::Write as _;
use tempfile::tempdir;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn arb_body_kind() -> impl Strategy<Value = BodyKindV1> {
    prop_oneof![
        Just(BodyKindV1::WorldAction),
        Just(BodyKindV1::JournalAppend),
        Just(BodyKindV1::CapDelegate),
        Just(BodyKindV1::CapRevoke),
        Just(BodyKindV1::SyncRange),
        Just(BodyKindV1::ReceiptAck),
    ]
}

fn arb_audience() -> impl Strategy<Value = AudienceV1> {
    prop_oneof![
        any::<[u8; 32]>().prop_map(AudienceV1::World),
        any::<[u8; 32]>().prop_map(AudienceV1::Node),
        "[a-z0-9._-]{1,24}".prop_map(AudienceV1::GraphNamespace),
    ]
}

fn arb_payload() -> impl Strategy<Value = PayloadV1> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..96).prop_map(PayloadV1::Inline),
        (any::<[u8; 32]>(), any::<u64>())
            .prop_map(|(blake3, len)| PayloadV1::BlobRef { blake3, len }),
    ]
}

fn arb_journal_link() -> impl Strategy<Value = Option<JournalLinkV1>> {
    prop_oneof![
        Just(None),
        (any::<[u8; 32]>(), any::<[u8; 32]>(), any::<u64>()).prop_map(
            |(start_id, prev_hash, seq)| Some(JournalLinkV1 {
                start_id,
                prev_hash,
                seq,
            })
        ),
    ]
}

fn arb_envelope_kind() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept),
    ]
}

fn arb_sorted_scope() -> impl Strategy<Value = Vec<String>> {
    prop::collection::btree_set("[a-z]{1,8}\\.[a-z]{1,8}", 1..=5)
        .prop_map(|set| set.into_iter().collect())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn reply_route_canonical_roundtrip_and_trailing_byte_rejection(
        adapter in "[a-z0-9_-]{1,16}",
        address in prop::collection::vec(any::<u8>(), 0..64),
        min_security_tier in 0_u8..=3_u8,
        correlation in prop::option::of(prop::collection::vec(any::<u8>(), 0..32)),
        extra_byte in any::<u8>(),
    ) {
        let route = ReplyRouteV1 {
            adapter,
            address,
            min_security_tier,
            correlation,
        };
        let encoded = route.encode().unwrap();
        let decoded = ReplyRouteV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &route);
        prop_assert_eq!(route.hash().unwrap(), decoded.hash().unwrap());

        let mut with_trailing = encoded;
        with_trailing.push(extra_byte);
        prop_assert!(matches!(
            ReplyRouteV1::decode(&with_trailing),
            Err(EnvelopeError::Malformed(_))
        ));
    }

    #[test]
    fn capability_chain_delegation_attenuates_and_verifies(
        root_seed in any::<[u8; 32]>(),
        delegate_seed in any::<[u8; 32]>(),
        impostor_seed in any::<[u8; 32]>(),
        root_scope in arb_sorted_scope(),
        root_exp in 1_000_u64..10_000_000_u64,
        delta in 0_u64..500_u64,
    ) {
        prop_assume!(root_seed != impostor_seed);
        let root_key = SigningKey::from_bytes(&root_seed);
        let delegate_key = SigningKey::from_bytes(&delegate_seed);
        let impostor_key = SigningKey::from_bytes(&impostor_seed);

        let mut chain = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: root_scope.clone(),
            root_expires_at_ms: root_exp,
            links: Vec::new(),
        };
        let root_id = chain.root_cap_id().unwrap();
        prop_assert_eq!(chain.cap_ids().unwrap(), vec![root_id]);

        // Impostor cannot delegate on behalf of the root holder.
        let wrong = chain.delegate(
            &impostor_key,
            delegate_key.verifying_key().to_bytes(),
            root_scope.clone(),
            root_exp.saturating_sub(delta).max(1),
        );
        prop_assert!(matches!(wrong, Err(EnvelopeError::Chain(_))));

        // Valid narrowed delegation succeeds and produces 2 capability IDs.
        let narrowed_scope = vec![root_scope[0].clone()];
        let narrowed_exp = root_exp.saturating_sub(delta).max(1);
        chain
            .delegate(
                &root_key,
                delegate_key.verifying_key().to_bytes(),
                narrowed_scope,
                narrowed_exp,
            )
            .unwrap();
        prop_assert_eq!(chain.cap_ids().unwrap().len(), 2);

        // Build and verify an envelope issued by the delegate.
        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id: [0x42; 16],
            issuer: delegate_key.verifying_key().to_bytes(),
            audience: AudienceV1::Node(root_key.verifying_key().to_bytes()),
            reply_route_hash: None,
            capability_proof: chain,
            body_kind: BodyKindV1::WorldAction,
            journal_link: None,
            not_before_ms: 0,
            expires_at_ms: narrowed_exp,
            replay_nonce: 1,
            payload: PayloadV1::Inline(b"ok".to_vec()),
        };
        let env = fields.sign(&delegate_key).unwrap();
        prop_assert!(env.verify().is_ok());
    }

    #[test]
    fn canonical_envelope_sign_encode_decode_verify_roundtrip(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        audience in arb_audience(),
        body_kind in arb_body_kind(),
        journal_link in arb_journal_link(),
        not_before_ms in any::<u64>(),
        expires_at_ms in any::<u64>(),
        replay_nonce in any::<u64>(),
        payload in arb_payload(),
        scope in arb_sorted_scope(),
        flip_idx in 0_usize..64_usize,
    ) {
        prop_assume!(seed != other_seed);
        let key = SigningKey::from_bytes(&seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let issuer = key.verifying_key().to_bytes();

        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer,
            audience,
            reply_route_hash: None,
            capability_proof: CapabilityChainV1 {
                root_issuer: issuer,
                root_scope: scope,
                root_expires_at_ms: 0,
                links: Vec::new(),
            },
            body_kind,
            journal_link,
            not_before_ms,
            expires_at_ms,
            replay_nonce,
            payload,
        };

        // Signing with a mismatched key is refused at sign time.
        prop_assert_eq!(
            fields.clone().sign(&other_key),
            Err(EnvelopeError::BadSignature)
        );

        let signed = fields.sign(&key).unwrap();
        prop_assert!(signed.verify().is_ok());

        let bytes = signed.encode().unwrap();
        let decoded = CanonicalEnvelopeV1::decode(&bytes).unwrap();
        prop_assert_eq!(&decoded, &signed);
        prop_assert_eq!(
            signed.content_hash().unwrap(),
            decoded.content_hash().unwrap()
        );

        // Trailing bytes are rejected by exact canonical decode.
        let mut trailing = bytes;
        trailing.push(0x00);
        prop_assert!(matches!(
            CanonicalEnvelopeV1::decode(&trailing),
            Err(EnvelopeError::Malformed(_))
        ));

        // Flipping a single signature bit invalidates verification.
        let mut tampered_sig = signed.clone();
        tampered_sig.signature.0[flip_idx] ^= 0x01;
        prop_assert_eq!(tampered_sig.verify(), Err(EnvelopeError::BadSignature));

        // Unsupported version is rejected even if structurally decoded.
        let mut bad_ver = signed;
        bad_ver.fields.env_version = ENV_VERSION.wrapping_add(1);
        prop_assert_eq!(
            bad_ver.verify(),
            Err(EnvelopeError::UnsupportedVersion(ENV_VERSION.wrapping_add(1)))
        );
    }

    #[test]
    fn unknown_carrier_name_fails_closed(
        suffix in "[a-z0-9]{4,16}",
        min_tier in 0_u8..=3_u8,
        encrypted in any::<bool>(),
    ) {
        let name = format!("unknown-carrier-{suffix}");
        prop_assert_eq!(
            check_carrier_floor(&name, min_tier, encrypted),
            Err(EnvelopeError::UnknownCarrier(name.clone()))
        );
        let route = ReplyRouteV1 {
            adapter: name.clone(),
            address: vec![1, 2, 3],
            min_security_tier: min_tier,
            correlation: None,
        };
        prop_assert_eq!(
            check_reply_route_floor(&route),
            Err(EnvelopeError::UnknownCarrier(name))
        );
    }

    #[test]
    fn friend_envelope_sign_verify_json_roundtrip_and_tamper_detection(
        sender_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        kind in arb_envelope_kind(),
        to in "[a-f0-9]{8,64}",
        audience in "[a-f0-9]{8,64}",
        request in prop::option::of("[a-f0-9]{8,32}"),
        at in any::<u64>(),
    ) {
        prop_assume!(sender_seed != other_seed);
        let key = SigningKey::from_bytes(&sender_seed);
        let other = SigningKey::from_bytes(&other_seed);
        let from_hex = hex_encode(&key.verifying_key().to_bytes());

        // Signing with a key that does not match `from` fails immediately.
        prop_assert!(
            Envelope::signed(&other, kind, &from_hex, &to, &audience, request.as_deref(), at)
                .is_err()
        );

        let env = Envelope::signed(
            &key,
            kind,
            &from_hex,
            &to,
            &audience,
            request.as_deref(),
            at,
        )
        .unwrap();
        prop_assert!(env.verify().is_ok());

        let json = serde_json::to_string(&env).unwrap();
        let parsed: Envelope = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&parsed, &env);
        prop_assert!(parsed.verify().is_ok());

        let mut tampered = env;
        tampered.at = tampered.at.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn outbox_durable_lifecycle_retry_giveup_withdraw_and_torn_tail(
        sender_seed in any::<[u8; 32]>(),
        target_seed in any::<[u8; 32]>(),
        base_now in 1_000_000_u64..10_000_000_000_u64,
        retry_count in 1_u32..MAX_ATTEMPTS,
    ) {
        let dir = tempdir().unwrap();
        let journal = dir.path().join("outbox.jsonl");

        let sender = SigningKey::from_bytes(&sender_seed);
        let target_key = SigningKey::from_bytes(&target_seed);
        let target = EndpointId::from_bytes(&target_key.verifying_key().to_bytes())
            .unwrap()
            .to_string();
        let from_hex = hex_encode(&sender.verifying_key().to_bytes());

        let env_withdraw = Envelope::signed(
            &sender,
            EnvelopeKind::FriendRequest,
            &from_hex,
            &target,
            "world-1",
            None,
            base_now,
        )
        .unwrap();
        let env_retry = Envelope::signed(
            &sender,
            EnvelopeKind::FriendAccept,
            &from_hex,
            &target,
            "world-1",
            Some(&env_withdraw.id),
            base_now,
        )
        .unwrap();

        let mut outbox = Outbox::open(&journal).unwrap();
        prop_assert!(outbox.is_empty());

        // Malformed target is rejected without mutating the queue.
        prop_assert!(outbox.enqueue("not-a-valid-endpoint", env_withdraw.clone()).is_err());
        prop_assert!(outbox.is_empty());

        outbox.enqueue(&target, env_withdraw.clone()).unwrap();
        outbox.enqueue(&target, env_retry.clone()).unwrap();
        // Duplicate enqueue is refused.
        prop_assert!(outbox.enqueue(&target, env_retry.clone()).is_err());
        prop_assert_eq!(outbox.len(), 2);
        prop_assert_eq!(outbox.pending_count(), 2);
        prop_assert_eq!(outbox.due_count(base_now), 2);

        // Unattempted entry can be withdrawn cleanly.
        outbox.withdraw(&env_withdraw.id).unwrap();
        prop_assert!(outbox.entry(&env_withdraw.id).is_none());
        prop_assert_eq!(outbox.len(), 1);

        // Record `retry_count` retries (< MAX_ATTEMPTS): entry stays pending.
        let mut now = base_now;
        for step in 0..retry_count {
            outbox
                .record(&env_retry.id, now, Outcome::Retry(format!("transient-{step}")))
                .unwrap();
            let e = outbox.entry(&env_retry.id).unwrap();
            prop_assert!(!e.is_finished());
            prop_assert_eq!(e.attempts, step + 1);
            prop_assert!(e.next_at > now);
            now = e.next_at;
        }
        // Once attempted, withdrawal is refused.
        prop_assert!(outbox.withdraw(&env_retry.id).is_err());

        // Simulate a crash leaving a torn trailing line without '\n'.
        {
            let mut file = OpenOptions::new().append(true).open(&journal).unwrap();
            file.write_all(b"{\"op\":\"withdrawn\",\"id\":\"truncated").unwrap();
            file.sync_all().unwrap();
        }

        // Reopen recovers prior state and drops the torn line.
        let mut reopened = Outbox::open(&journal).unwrap();
        prop_assert_eq!(reopened.len(), 1);
        prop_assert_eq!(reopened.pending_count(), 1);
        prop_assert_eq!(reopened.finished_count(), 0);
        let recovered = reopened.entry(&env_retry.id).unwrap();
        prop_assert_eq!(recovered.attempts, retry_count);
        prop_assert!(!recovered.is_finished());

        // Exhaust remaining attempts until MAX_ATTEMPTS -> Finish::GaveUp.
        for step in retry_count..MAX_ATTEMPTS {
            reopened
                .record(&env_retry.id, now, Outcome::Retry(format!("exhaust-{step}")))
                .unwrap();
            now = now.saturating_add(1);
        }
        let done = reopened.entry(&env_retry.id).unwrap();
        prop_assert_eq!(done.finish, Some(Finish::GaveUp));
        prop_assert_eq!(done.attempts, MAX_ATTEMPTS);
        prop_assert_eq!(reopened.pending_count(), 0);
        prop_assert_eq!(reopened.finished_count(), 1);
        // Recording again on a finished entry fails.
        prop_assert!(reopened.record(&env_retry.id, now, Outcome::Delivered).is_err());
    }
}
