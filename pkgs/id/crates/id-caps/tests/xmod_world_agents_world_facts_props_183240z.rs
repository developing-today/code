#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Property-based tests for `world_agents` and `world_facts` (`id-caps`, 183240z).
//! Refs #4403, #25105.

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::gemini_platform_declaration;
use id_caps::world_agents::{
    ConcurrencyCaps, EVENT_AGENT_JOIN, EVENT_AGENT_JOIN_REFUSED, EVENT_AGENT_LEAVE, NotPresent,
    WorldAgents,
};
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal, validate_world_facts,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn world_agents_caps_and_absent_agent_invariants(
        world_name in "[a-z][a-z0-9_-]{2,12}",
        role_a in "[a-z][a-z0-9_]{2,10}",
        role_b in "[a-z][a-z0-9_]{2,10}",
        cap_a in 0u32..=100u32,
        cap_b in 0u32..=100u32,
        agent_key in any::<[u8; 32]>(),
        now in 1u64..=10_000u64,
    ) {
        prop_assume!(role_a != role_b);
        let caps = ConcurrencyCaps::none()
            .with(role_a.clone(), cap_a)
            .with(role_b.clone(), cap_b);
        prop_assert_eq!(caps.cap(&role_a), Some(cap_a));
        prop_assert_eq!(caps.cap(&role_b), Some(cap_b));
        prop_assert_eq!(caps.cap("unconfigured_role"), None);

        let mut agents = WorldAgents::new(world_name.clone(), caps.clone());
        prop_assert_eq!(agents.world(), world_name.as_str());
        prop_assert_eq!(agents.caps().cap(&role_a), Some(cap_a));
        prop_assert_eq!(agents.holding(&role_a), 0);
        prop_assert!(agents.presence().is_empty());
        prop_assert!(agents.events().is_empty());
        prop_assert!(agents.session(&agent_key).is_none());
        prop_assert!(agents.spend(&agent_key, now).is_none());

        // Leaving when not present returns NotPresent without recording spurious events.
        let mut store = QuotaLedgerStore::default();
        prop_assert_eq!(
            agents.leave(&agent_key, &mut store, now),
            Err(NotPresent { agent_key })
        );
        prop_assert!(agents.events().is_empty());

        // Updating caps replaces the map cleanly.
        agents.set_caps(ConcurrencyCaps::none());
        prop_assert_eq!(agents.caps().cap(&role_a), None);

        prop_assert_ne!(EVENT_AGENT_JOIN, EVENT_AGENT_LEAVE);
        prop_assert_ne!(EVENT_AGENT_JOIN, EVENT_AGENT_JOIN_REFUSED);
    }

    #[test]
    fn world_facts_canonical_roundtrip_sign_and_validation_invariants(
        op_seed in any::<[u8; 32]>(),
        plat_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9_-]{2,12}",
        ruleset in "[a-z][a-z0-9_-]{2,12}",
        epoch in 1u64..=100_000u64,
        issued_at in 1u64..=1_000_000u64,
        ttl in 1u64..=100_000u64,
        policy_idx in 0u8..3u8,
    ) {
        let op_sk = SigningKey::from_bytes(&op_seed);
        let plat_sk = SigningKey::from_bytes(&plat_seed);
        let op_id = ProviderIdentity::from_verifying_key(&op_sk.verifying_key());
        let plat_id = ProviderIdentity::from_verifying_key(&plat_sk.verifying_key());

        let platform = gemini_platform_declaration(plat_id, 1, issued_at);
        let policy = match policy_idx {
            0 => PersistencePolicy::Ephemeral,
            1 => PersistencePolicy::LocalDurable,
            _ => PersistencePolicy::ReplicatedDurable,
        };
        prop_assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));
        prop_assert_eq!(PersistencePolicy::from_name("unknown-policy"), None);

        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name,
            operator: op_id,
            epoch,
            ruleset,
            exercised_capabilities: vec!["layout.self".to_owned()],
            persistence_policy: policy,
            platform_digest: platform.digest(),
            issued_at,
            expires_at: Some(issued_at.saturating_add(ttl)),
        };

        // Canonical bytes round-trip and digest determinism.
        let bytes = facts.canonical_bytes();
        let decoded = WorldFacts::from_canonical_bytes(&bytes).unwrap();
        prop_assert_eq!(&decoded, &facts);
        prop_assert_eq!(decoded.digest(), facts.digest());
        prop_assert_eq!(facts.digest().len(), 64);

        // Truncated wire bytes fail closed with MalformedEncoding.
        prop_assert_eq!(
            WorldFacts::from_canonical_bytes(&bytes[..bytes.len() / 2]),
            Err(WorldFactsRefusal::MalformedEncoding)
        );

        // Signed round-trip and full verify_and_validate.
        let signed = SignedWorldFacts::sign(facts.clone(), &op_sk);
        let wire = signed.to_bytes();
        let decoded_signed = SignedWorldFacts::from_bytes(&wire).unwrap();
        prop_assert_eq!(&decoded_signed, &signed);
        prop_assert!(decoded_signed.verify_and_validate(&platform, Some(epoch - 1)).is_ok());

        // Non-forward epoch refused.
        prop_assert_eq!(
            validate_world_facts(&facts, &platform, Some(epoch)),
            Err(WorldFactsRefusal::EpochNotForward { previous: epoch, offered: epoch })
        );

        // Unoffered capability refused.
        let mut bad_cap = facts.clone();
        bad_cap.exercised_capabilities = vec!["http.fetch".to_owned()];
        prop_assert_eq!(
            validate_world_facts(&bad_cap, &platform, None),
            Err(WorldFactsRefusal::CapabilityNotOffered("http.fetch".to_owned()))
        );

        // Bad platform digest refused.
        let mut bad_dig = facts;
        bad_dig.platform_digest = "0".repeat(64);
        if bad_dig.platform_digest != platform.digest() {
            prop_assert_eq!(
                validate_world_facts(&bad_dig, &platform, None),
                Err(WorldFactsRefusal::PlatformDigestMismatch)
            );
        }

        // Signature tamper fails verification.
        let mut tampered = signed;
        tampered.signature[0] ^= 0x80;
        prop_assert_eq!(tampered.verify_signature(), Err(WorldFactsRefusal::BadSignature));
    }
}
