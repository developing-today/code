//! Property-based tests for `envelope` and `chained_message` (Run 31).

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    CHAINED_MESSAGE_KIND, ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet, MAX_HOPS,
    MAX_INLINE_CONTENT_BYTES, MAX_PREDECESSORS, MAX_TEXT_BYTES, RelayRefusal, RelayedMessage,
    check_hop_chain, relay_refusal,
};
use id_sync::envelope::{Envelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN};
use proptest::prelude::*;

fn hex_of(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

proptest! {
    #[test]
    fn friend_envelope_sign_verify_and_tamper_detection(
        seed in any::<[u8; 32]>(),
        is_accept in any::<bool>(),
        to in "[a-f0-9]{8,32}",
        audience in "[a-z0-9-]{3,24}",
        at in any::<u64>()
    ) {
        let key = SigningKey::from_bytes(&seed);
        let from = hex_of(&key.verifying_key().to_bytes());
        let kind = if is_accept {
            EnvelopeKind::FriendAccept
        } else {
            EnvelopeKind::FriendRequest
        };
        let req = if is_accept { Some("req-001") } else { None };
        let env = Envelope::signed(&key, kind, &from, &to, &audience, req, at)
            .map_err(|err| TestCaseError::fail(format!("sign valid friend envelope: {err:?}")))?;
        prop_assert!(env.verify().is_ok());

        // JSON round-trip preserves exact struct and verification.
        let json = serde_json::to_string(&env)?;
        let parsed: Envelope = serde_json::from_str(&json)?;
        prop_assert_eq!(&parsed, &env);
        prop_assert!(parsed.verify().is_ok());

        // Tampering with timestamp must invalidate signature.
        let mut tampered = env;
        tampered.at = tampered.at.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());
        prop_assert_eq!(FRIEND_ENVELOPE_DOMAIN, "id/friend-envelope");
    }

    #[test]
    fn chained_envelope_hop_append_and_dedupe_invariants(
        origin_seed in any::<[u8; 32]>(),
        relay1_seed in any::<[u8; 32]>(),
        relay2_seed in any::<[u8; 32]>(),
        group in "[a-z0-9-]{3,24}",
        class in "[a-z0-9.]{3,24}",
        seq in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..64),
        at in 1u64..1_000_000
    ) {
        prop_assume!(relay1_seed != relay2_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay1 = SigningKey::from_bytes(&relay1_seed);
        let relay2 = SigningKey::from_bytes(&relay2_seed);

        let env = ChainedEnvelope::signed(
            &origin_key,
            &group,
            seq,
            Vec::new(),
            &class,
            ChainedContent::Inline { bytes: payload },
            at,
        )
        .map_err(|err| TestCaseError::fail(format!("sign chained envelope: {err:?}")))?;
        prop_assert!(env.verify().is_ok());

        let msg_id = env.message_id().map_err(|err| TestCaseError::fail(format!("message_id: {err:?}")))?;
        let mut relayed = RelayedMessage::new(env.clone());
        let initial_id = relayed.message_id().map_err(|err| TestCaseError::fail(format!("relayed message_id: {err:?}")))?;
        prop_assert_eq!(&initial_id, &msg_id);

        // Appending valid hops preserves message_id and passes check_hop_chain.
        relayed.append_hop(&relay1, at + 1).map_err(|err| TestCaseError::fail(format!("append hop 1: {err:?}")))?;
        relayed.append_hop(&relay2, at + 2).map_err(|err| TestCaseError::fail(format!("append hop 2: {err:?}")))?;
        let after_hops = relayed.message_id().map_err(|err| TestCaseError::fail(format!("id unchanged: {err:?}")))?;
        prop_assert_eq!(&after_hops, &msg_id);
        prop_assert!(relayed.check_hops().is_ok());
        prop_assert!(check_hop_chain(&msg_id, &relayed.hops, DEFAULT_MAX_HOPS).is_ok());

        // Loop detection: relay1 is already in chain.
        let relay1_id = hex_of(&relay1.verifying_key().to_bytes());
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &relay1_id, DEFAULT_MAX_HOPS),
            Some(RelayRefusal::AlreadyInChain)
        );

        // Cap enforcement: hops.len() == 2 with max_hops == 2 returns CapReached for fresh relay.
        prop_assert_eq!(
            relay_refusal(&relayed.hops, "fresh-relay-id", 2),
            Some(RelayRefusal::CapReached)
        );

        // DedupeSet observes fresh once, then marks duplicate.
        let mut dedupe = DedupeSet::with_capacity(4);
        let first = dedupe.observe(&env).map_err(|err| TestCaseError::fail(format!("first observe: {err:?}")))?;
        prop_assert!(first);
        let accepted_again = dedupe.observe(&env).map_err(|err| TestCaseError::fail(format!("second observe is duplicate: {err:?}")))?;
        prop_assert!(!accepted_again);
        prop_assert!(dedupe.contains(&msg_id));
        prop_assert_eq!(dedupe.len(), 1);

        prop_assert_eq!(CHAINED_MESSAGE_KIND, "chained.message");
        prop_assert!(MAX_HOPS >= DEFAULT_MAX_HOPS);
        prop_assert!(MAX_INLINE_CONTENT_BYTES > 0);
        prop_assert!(MAX_PREDECESSORS > 0);
        prop_assert!(MAX_TEXT_BYTES > 0);
    }
}
