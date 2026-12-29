//! Property-based tests for `agent_majority`, `declaration`, and `revocation_freshness`.
//!
//! Covers world-profile/visitor-act scope requirements and roster invariants,
//! provider declaration contract compatibility and canonical digest determinism,
//! and revocation freshness contract lattice (`stricter_of`) and fail-closed
//! `decide` age/future-clock checks.

use id_caps::agent_majority::{
    Entrant, ParticipantKind, PresenceRoster, ProfileStore, VisitorAct, WorldProfile,
    starter_visitor_role,
};
use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, ContractVersion, DeclarationRefusal, DeclarationRegistry,
    DeclarationScope, ProviderDeclaration, TtlClass, host_attested_identity,
};
use id_caps::revocation_freshness::{
    FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts, PolicyPosition,
    decide,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, ProviderKind, ProviderSide};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

proptest! {
    #[test]
    fn agent_majority_profiles_and_presence_roster_invariants(
        world in "[a-z0-9_-]{1,16}",
        owner in "[a-z0-9_-]{1,16}",
        human_key in any::<[u8; 32]>(),
        human_name in "[A-Za-z][A-Za-z0-9_-]{0,15}",
        now in 1u64..1_000_000,
    ) {
        prop_assert!(starter_visitor_role().validate().is_ok());

        let ordinary = WorldProfile::ordinary();
        let majority = WorldProfile::agent_majority();
        prop_assert!(!ordinary.agent_majority);
        prop_assert!(majority.agent_majority);

        let store = ProfileStore::new(&world, &owner);
        prop_assert_eq!(store.version(), 0);
        prop_assert!(store.events().is_empty());

        prop_assert_eq!(VisitorAct::PostChat.needed_scope(), Some(WorldScopes::CHAT));
        prop_assert_eq!(
            VisitorAct::Override {
                board: "b".to_owned(),
                item: 1,
            }.needed_scope(),
            None
        );

        let mut roles = id_caps::role_config::RoleRegistry::new(&world);
        roles.install_starters(&owner, now);
        let _ = roles.upsert(starter_visitor_role(), &owner, now);
        let mut roster = PresenceRoster::new(&world);
        let entrant = Entrant::Human {
            key: human_key,
            name: human_name.clone(),
            role: "visitor".to_owned(),
        };
        prop_assert!(roster.enter(&roles, entrant, now).is_ok());
        let view = roster.view(&majority);
        prop_assert_eq!(view.humans, 1);
        prop_assert_eq!(view.agents, 0);
        prop_assert_eq!(view.lines.len(), 1);
        prop_assert_eq!(view.lines[0].kind, ParticipantKind::Human);
        prop_assert!(view.lines[0].owner.is_none());

        roster.leave(&human_key);
        let after = roster.view(&majority);
        prop_assert_eq!(after.humans, 0);
        prop_assert!(after.lines.is_empty());
    }

    #[test]
    fn declaration_contract_version_and_canonical_digest_invariants(
        major_a in 0u32..10,
        minor_a in 0u32..50,
        minor_b in 0u32..50,
        name in "[a-z][a-z0-9._-]{1,20}",
        instance in "[a-z0-9_-]{1,12}",
        epoch in 1u64..1_000,
        version in 1u64..1_000,
        issued_at in 1u64..1_000_000,
    ) {
        let va = ContractVersion { major: major_a, minor: minor_a };
        let vb = ContractVersion { major: major_a, minor: minor_b };
        let vc = ContractVersion { major: major_a + 1, minor: minor_a };
        prop_assert!(va.compatible_with(&va));
        prop_assert!(va.compatible_with(&vb));
        prop_assert!(!va.compatible_with(&vc));

        let id1 = host_attested_identity(&name);
        let id2 = host_attested_identity(&name);
        prop_assert_eq!(id1, id2);
        prop_assert_eq!(id1.to_hex().len(), 64);

        let decl = ProviderDeclaration {
            format_version: CURRENT_FORMAT_VERSION,
            provider: id1,
            instance,
            name,
            side: ProviderSide::Host,
            kind: ProviderKind::Request,
            manifest_version: version,
            epoch,
            scope: DeclarationScope::World("world-1".to_owned()),
            ttl_class: TtlClass::Static,
            issued_at,
            expires_at: None,
            capabilities: Vec::new(),
            extensions: Vec::new(),
        };
        prop_assert_eq!(decl.canonical_bytes(), decl.canonical_bytes());
        prop_assert_eq!(decl.digest().len(), 64);

        let mut reg = DeclarationRegistry::new();
        let loaded = reg.load_static_catalog(&PROVIDER_REGISTRY);
        prop_assert!(!loaded.is_empty());
        prop_assert_eq!(reg.mark_live("nonexistent-digest"), Err(DeclarationRefusal::UnknownManifest));
    }

    #[test]
    fn revocation_freshness_stricter_of_and_decide_age_bounds(
        ns in "[a-z0-9._-]{1,20}",
        age_a in 1u64..10_000,
        age_b in 1u64..10_000,
        confirmed_at in 10_000u64..100_000,
        delta in 0u64..20_000,
    ) {
        let ca = FreshnessContract::max_age(age_a);
        let cb = FreshnessContract::max_age(age_b);
        let Ok(stricter) = ca.stricter_of(&cb) else {
            prop_assert!(false, "max_age contracts must always merge without conflict");
            return Ok(());
        };
        prop_assert_eq!(stricter.max_age_secs(), Some(age_a.min(age_b)));
        prop_assert!(stricter.is_fail_closed());

        // Unconfirmed position under max_age fails closed with NeverConfirmed.
        let unconf = PolicyPosition::unconfirmed(Default::default());
        prop_assert_eq!(
            decide(&ns, &ca, &unconf, confirmed_at),
            FreshnessDecision::Refuse(FreshnessRefusal::NeverConfirmed)
        );

        // Serve-and-name serves unconfirmed positions.
        let lax = FreshnessContract::serve_and_name();
        prop_assert!(!lax.is_fail_closed());
        prop_assert!(matches!(
            decide(&ns, &lax, &unconf, confirmed_at),
            FreshnessDecision::Serve(_)
        ));

        // Confirmed in future fails closed with ConfirmedInFuture.
        let conf = PolicyPosition::confirmed(Default::default(), confirmed_at);
        let earlier = confirmed_at.saturating_sub(1);
        let refused_future = matches!(
            decide(&ns, &ca, &conf, earlier),
            FreshnessDecision::Refuse(FreshnessRefusal::ConfirmedInFuture { .. })
        );
        prop_assert!(refused_future);

        // Confirmed at `confirmed_at` checked at `confirmed_at + delta` serves iff `delta <= age_a`.
        let now = confirmed_at.saturating_add(delta);
        let mut table = NamespaceContracts::new();
        table.declare(&ns, ca);
        match table.decide(&ns, &conf, now) {
            FreshnessDecision::Serve(pos) => {
                prop_assert!(delta <= age_a);
                prop_assert_eq!(pos.age_secs, Some(delta));
            }
            FreshnessDecision::Refuse(FreshnessRefusal::Stale { age_secs, max_age_secs }) => {
                prop_assert!(delta > age_a);
                prop_assert_eq!(age_secs, delta);
                prop_assert_eq!(max_age_secs, age_a);
            }
            other => prop_assert!(false, "unexpected freshness decision: {other:?}"),
        }
    }
}
