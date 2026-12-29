//! Cross-module property-based tests for `canonical_envelope`, `envelope`, and `envelope_outbox`
//! (Run 17 audit slice: `canonical_envelope+envelope+envelope_outbox`).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{CapabilityChainV1, ENV_VERSION, ReplyRouteV1};
use id_sync::envelope::{Envelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN};
use id_sync::envelope_outbox::{
    Finish, MAX_ATTEMPTS, MAX_FINISHED_ENTRIES, Outbox, Outcome, Payload,
};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn hex_encode_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn sorted_unique_scope() -> impl Strategy<Value = Vec<String>> {
    proptest::collection::btree_set("[a-z][a-z0-9._-]{1,15}", 1..=6)
        .prop_map(|set: BTreeSet<String>| set.into_iter().collect())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn reply_route_v1_roundtrip_hash_determinism_and_trailing_rejection(
        adapter in "[a-z0-9_-]{1,24}",
        address in proptest::collection::vec(any::<u8>(), 0..=64),
        min_security_tier in any::<u8>(),
        correlation in proptest::option::of(proptest::collection::vec(any::<u8>(), 0..=32)),
    ) {
        let route = ReplyRouteV1 {
            adapter,
            address,
            min_security_tier,
            correlation,
        };
        let bytes = route
            .encode()
            .map_err(|err| TestCaseError::fail(format!("ReplyRouteV1::encode failed: {err}")))?;
        let decoded = ReplyRouteV1::decode(&bytes)
            .map_err(|err| TestCaseError::fail(format!("ReplyRouteV1::decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &route);

        let h1 = route
            .hash()
            .map_err(|err| TestCaseError::fail(format!("ReplyRouteV1::hash failed: {err}")))?;
        let h2 = decoded
            .hash()
            .map_err(|err| TestCaseError::fail(format!("decoded ReplyRouteV1::hash failed: {err}")))?;
        prop_assert_eq!(h1, h2);

        let mut trailing = bytes;
        trailing.push(0x00);
        prop_assert!(ReplyRouteV1::decode(&trailing).is_err());
    }

    #[test]
    fn capability_chain_v1_delegation_attenuation_and_escalation_rejection(
        root_seed in any::<[u8; 32]>(),
        delegate_seed in any::<[u8; 32]>(),
        scope in sorted_unique_scope(),
        root_expiry in 1_000_u64..=1_000_000_u64,
        delta in 0_u64..=500_u64,
    ) {
        let root_key = SigningKey::from_bytes(&root_seed);
        let delegate_key = SigningKey::from_bytes(&delegate_seed);
        let root_pub = root_key.verifying_key().to_bytes();
        let delegate_pub = delegate_key.verifying_key().to_bytes();

        let mut chain = CapabilityChainV1 {
            root_issuer: root_pub,
            root_scope: scope.clone(),
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        prop_assert_eq!(chain.holder(), root_pub);
        prop_assert_eq!(chain.effective_scope(), scope.as_slice());
        prop_assert!(chain.verify().is_ok());

        let attenuated_scope = vec![scope[0].clone()];
        let attenuated_expiry = root_expiry.saturating_sub(delta).max(1);
        chain
            .delegate(
                &root_key,
                delegate_pub,
                attenuated_scope.clone(),
                attenuated_expiry,
            )
            .map_err(|err| TestCaseError::fail(format!("delegate failed: {err}")))?;

        prop_assert_eq!(chain.holder(), delegate_pub);
        prop_assert_eq!(chain.effective_scope(), attenuated_scope.as_slice());
        prop_assert!(chain.verify().is_ok());

        let cap_ids = chain
            .cap_ids()
            .map_err(|err| TestCaseError::fail(format!("cap_ids failed: {err}")))?;
        prop_assert_eq!(cap_ids.len(), 2);

        // Escalating scope beyond root_scope must be rejected by verify().
        let mut escalated = CapabilityChainV1 {
            root_issuer: root_pub,
            root_scope: scope,
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        let extra_scope = vec!["zzz.ungranted.ability".to_owned()];
        escalated
            .delegate(&root_key, delegate_pub, extra_scope, attenuated_expiry)
            .map_err(|err| TestCaseError::fail(format!("escalated delegate failed: {err}")))?;
        prop_assert!(escalated.verify().is_err());
    }

    #[test]
    fn friend_envelope_sign_verify_tamper_and_outbox_lifecycle(
        sender_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        is_accept in any::<bool>(),
        to_acct in "[0-9a-f]{64}",
        audience in "[0-9a-f]{64}",
        at_ms in 1_000_u64..=10_000_000_u64,
        retry_count in 1_u32..=3_u32,
    ) {
        prop_assume!(sender_seed != other_seed);
        let sender_key = SigningKey::from_bytes(&sender_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let sender_hex = hex_encode_bytes(&sender_key.verifying_key().to_bytes());
        let other_hex = hex_encode_bytes(&other_key.verifying_key().to_bytes());
        let kind = if is_accept {
            EnvelopeKind::FriendAccept
        } else {
            EnvelopeKind::FriendRequest
        };
        let req_id = if is_accept { Some("req-0001") } else { None };

        // Mismatched sender ID must be rejected at sign time (#8843).
        prop_assert!(
            Envelope::signed(&sender_key, kind, &other_hex, &to_acct, &audience, req_id, at_ms)
                .is_err()
        );

        let env = Envelope::signed(
            &sender_key,
            kind,
            &sender_hex,
            &to_acct,
            &audience,
            req_id,
            at_ms,
        )
        .map_err(|err| TestCaseError::fail(format!("Envelope::signed failed: {err}")))?;
        prop_assert!(env.verify().is_ok());

        // Tampering with timestamp must fail verification.
        let mut tampered = env.clone();
        tampered.at = tampered.at.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());

        // Outbox enqueue -> due -> retry -> delivered -> reopen persistence.
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let journal = dir.path().join("outbox.jsonl");
        let id = env.id.clone();
        let target = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        prop_assert_eq!(Payload::Envelope(env.clone()).key(target), id.clone());

        {
            let mut outbox = Outbox::open(&journal)
                .map_err(|err| TestCaseError::fail(format!("Outbox::open failed: {err}")))?;
            outbox
                .enqueue(target, env)
                .map_err(|err| TestCaseError::fail(format!("Outbox::enqueue failed: {err}")))?;
            prop_assert!(outbox.due(at_ms).contains(&id));

            let mut now = at_ms;
            for step in 1..=retry_count {
                outbox
                    .record(&id, now, Outcome::Retry(format!("transient-{step}")))
                    .map_err(|err| TestCaseError::fail(format!("Outbox::record retry failed: {err}")))?;
                let Some(entry) = outbox.entry(&id) else {
                    return Err(TestCaseError::fail("entry missing after retry"));
                };
                prop_assert_eq!(entry.attempts, step);
                prop_assert_eq!(entry.finish, None);
                now = entry.next_at;
            }

            outbox
                .record(&id, now, Outcome::Delivered)
                .map_err(|err| TestCaseError::fail(format!("Outbox::record delivered failed: {err}")))?;
            prop_assert!(outbox.due(now.saturating_add(1_000_000)).is_empty());
        }

        let reopened = Outbox::open(&journal)
            .map_err(|err| TestCaseError::fail(format!("Outbox reopen failed: {err}")))?;
        let Some(entry) = reopened.entry(&id) else {
            return Err(TestCaseError::fail("delivered entry missing after reopen"));
        };
        prop_assert_eq!(entry.finish, Some(Finish::Delivered));
    }
}

#[test]
fn canonical_envelope_and_outbox_constants_hold() {
    assert_eq!(ENV_VERSION, 1);
    assert_eq!(FRIEND_ENVELOPE_DOMAIN, "id/friend-envelope");
    assert!(MAX_ATTEMPTS >= 1);
    assert!(MAX_FINISHED_ENTRIES >= 1);
}
