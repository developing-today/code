//! Cross-module property-based tests for `agent_majority`, `quota_cap`,
//! and `composition_purity` (`id-caps` audit batch `20261227-230031z`,
//! Refs #20785, Refs #4403).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cmp::Ordering;
use std::collections::BTreeSet;

use id_caps::account_quota::AccountQuotas;
use id_caps::agent_majority::{
    DEFAULT_SUMMARY_CADENCE_SECS, EVENT_PROFILE_SET, ProfileStore, ReviewProminence, VISITOR_ROLE,
    VisitorDefaults, VisitorError, WorldProfile, starter_visitor_role,
};
use id_caps::composition_purity::{
    CapabilityProfile, CompositionLedgers, CompositionMode, ISOLATION_BOUNDARY_VIOLATION,
    build_ledgers, check_cross_boundary_call, evaluate,
};
use id_caps::quota_cap::{ExactShare, QuotaCapError, ResourceDimension, ResourceVector};
use id_caps::role_config::RoleRegistry;
use id_caps::world_caps::{CapError, Decision, PROVIDER_REGISTRY, UNKNOWN_CAP_USAGE_KEY};
use proptest::prelude::*;
use serde_json::json;

fn arb_prominence() -> impl Strategy<Value = ReviewProminence> {
    prop_oneof![
        Just(ReviewProminence::Collapsed),
        Just(ReviewProminence::Normal),
        Just(ReviewProminence::Prominent),
    ]
}

fn arb_vec(max_val: u64) -> impl Strategy<Value = ResourceVector> {
    (
        0..=max_val,
        0..=max_val,
        0..=max_val,
        0..=max_val,
        0..=max_val,
        0..=max_val,
    )
        .prop_map(|(a, b, c, d, e, f)| ResourceVector::from_array([a, b, c, d, e, f]))
}

fn arb_pos_vec(max_val: u64) -> impl Strategy<Value = ResourceVector> {
    (
        1..=max_val,
        1..=max_val,
        1..=max_val,
        1..=max_val,
        1..=max_val,
        1..=max_val,
    )
        .prop_map(|(a, b, c, d, e, f)| ResourceVector::from_array([a, b, c, d, e, f]))
}

fn arb_dim() -> impl Strategy<Value = ResourceDimension> {
    prop_oneof![
        Just(ResourceDimension::ComputeFuel),
        Just(ResourceDimension::MemoryBytes),
        Just(ResourceDimension::StorageBytes),
        Just(ResourceDimension::IngressBandwidthBps),
        Just(ResourceDimension::EgressBandwidthBps),
        Just(ResourceDimension::ConcurrentSlots),
    ]
}

fn make_registry(world: &str, owner: &str, now: u64) -> RoleRegistry {
    let mut registry = RoleRegistry::new(world);
    let _ = registry.upsert(starter_visitor_role(), owner, now);
    registry
}

proptest! {
    /// Suite 1: `ProfileStore` enforces owner-only writes, rejects zero cadence
    /// and unknown visitor roles, increments version on valid updates, and
    /// audits every decision under `EVENT_PROFILE_SET`.
    #[test]
    fn agent_majority_profile_store_owner_only_validation_and_audit(
        world in "[a-z0-9_-]{2,12}",
        owner in "[a-z]{3,10}",
        impostor in "[a-z]{3,10}",
        cadence in 1_u64..86_400_u64,
        prominence in arb_prominence(),
        presence_emphasis in any::<bool>(),
        agent_majority in any::<bool>(),
        now in 1_000_u64..100_000_u64,
    ) {
        prop_assume!(owner != impostor);
        let registry = make_registry(&world, &owner, now);
        let mut store = ProfileStore::new(world.clone(), owner.clone());
        prop_assert_eq!(store.version(), 0);
        prop_assert_eq!(store.profile(), &WorldProfile::ordinary());

        let valid_profile = WorldProfile {
            agent_majority,
            visitor_role: VISITOR_ROLE.to_owned(),
            visitor_defaults: VisitorDefaults {
                presence_emphasis,
                summary_cadence_secs: cadence,
                review_prominence: prominence,
            },
            population: Default::default(),
        };

        // 1. Non-owner is refused without bumping version.
        let r_non_owner = store.set(&registry, &impostor, valid_profile.clone(), now + 1);
        prop_assert_eq!(r_non_owner, Err(VisitorError::NotOwner));
        prop_assert_eq!(store.version(), 0);

        // 2. Zero summary_cadence_secs is refused as BadProfile.
        let mut bad_cadence = valid_profile.clone();
        bad_cadence.visitor_defaults.summary_cadence_secs = 0;
        let r_bad = store.set(&registry, &owner, bad_cadence, now + 2);
        prop_assert_eq!(r_bad, Err(VisitorError::BadProfile));
        prop_assert_eq!(store.version(), 0);

        // 3. Unknown visitor_role is refused as UnknownRole.
        let mut unknown_role = valid_profile.clone();
        unknown_role.visitor_role = "nonexistent-role".to_owned();
        let r_unknown = store.set(&registry, &owner, unknown_role, now + 3);
        prop_assert_eq!(r_unknown, Err(VisitorError::UnknownRole));
        prop_assert_eq!(store.version(), 0);

        // 4. Valid owner update succeeds and increments version to 1.
        let ver = store.set(&registry, &owner, valid_profile.clone(), now + 4).unwrap();
        prop_assert_eq!(ver, 1);
        prop_assert_eq!(store.version(), 1);
        prop_assert_eq!(store.profile(), &valid_profile);
        prop_assert_eq!(store.to_json()["version"].clone(), json!(1));
        prop_assert_eq!(store.to_json()["world"].clone(), json!(world));

        // All 4 attempts were audited as EVENT_PROFILE_SET.
        prop_assert_eq!(store.events().len(), 4);
        for ev in store.events() {
            prop_assert_eq!(ev.kind.as_str(), EVENT_PROFILE_SET);
        }
    }

    /// Suite 2: `WorldProfile` and `VisitorDefaults` serde JSON round-trips
    /// preserve all fields and reject unknown fields (`deny_unknown_fields`).
    #[test]
    fn agent_majority_world_profile_and_visitor_defaults_serde_roundtrip(
        agent_majority in any::<bool>(),
        presence_emphasis in any::<bool>(),
        cadence in 1_u64..100_000_u64,
        prominence in arb_prominence(),
    ) {
        prop_assert_eq!(ReviewProminence::default(), ReviewProminence::Normal);
        prop_assert_eq!(
            VisitorDefaults::default().summary_cadence_secs,
            DEFAULT_SUMMARY_CADENCE_SECS
        );
        let starter_am = WorldProfile::agent_majority();
        prop_assert!(starter_am.agent_majority);
        prop_assert!(starter_am.visitor_defaults.presence_emphasis);
        prop_assert_eq!(
            starter_am.visitor_defaults.review_prominence,
            ReviewProminence::Prominent
        );

        let profile = WorldProfile {
            agent_majority,
            visitor_role: VISITOR_ROLE.to_owned(),
            visitor_defaults: VisitorDefaults {
                presence_emphasis,
                summary_cadence_secs: cadence,
                review_prominence: prominence,
            },
            population: Default::default(),
        };
        let encoded = serde_json::to_string(&profile).unwrap();
        let decoded: WorldProfile = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, profile);

        let mut raw = serde_json::to_value(&starter_am).unwrap();
        raw.as_object_mut()
            .unwrap()
            .insert("unknown_extra".to_owned(), json!(true));
        prop_assert!(serde_json::from_value::<WorldProfile>(raw).is_err());
    }

    /// Suite 3: `ResourceVector` array round-trips, checked arithmetic,
    /// `component_min` lattice laws, and `is_dominated_by` / `first_exceeding_dimension`.
    #[test]
    fn quota_cap_resource_vector_arithmetic_domination_and_component_min(
        a in arb_vec(1_000_000),
        b in arb_vec(1_000_000),
        factor in 0_u64..100_u64,
    ) {
        prop_assert_eq!(ResourceVector::from_array(a.as_array()), a);
        for dim in ResourceDimension::ALL {
            let idx = ResourceDimension::ALL
                .iter()
                .position(|d| *d == dim)
                .unwrap();
            prop_assert_eq!(a.get(dim), a.as_array()[idx]);
        }

        let sum = a.checked_add(b).unwrap();
        prop_assert_eq!(sum.checked_sub(b), Some(a));
        prop_assert!(a.is_dominated_by(&sum));
        prop_assert!(b.is_dominated_by(&sum));

        let sat = a.saturating_sub(b);
        for dim in ResourceDimension::ALL {
            prop_assert_eq!(sat.get(dim), a.get(dim).saturating_sub(b.get(dim)));
        }

        let scaled = a.checked_mul_scalar(factor).unwrap();
        for dim in ResourceDimension::ALL {
            prop_assert_eq!(scaled.get(dim), a.get(dim) * factor);
        }

        // Overflow detection on u64::MAX.
        let max_v = ResourceVector::from_array([u64::MAX; 6]);
        let one_v = ResourceVector::from_array([1; 6]);
        prop_assert_eq!(max_v.checked_add(one_v), None);
        prop_assert_eq!(ResourceVector::ZERO.checked_sub(one_v), None);
        prop_assert!(ResourceVector::ZERO.is_zero());

        // component_min is commutative and dominated by both operands.
        let m_ab = a.component_min(b);
        let m_ba = b.component_min(a);
        prop_assert_eq!(m_ab, m_ba);
        prop_assert!(m_ab.is_dominated_by(&a));
        prop_assert!(m_ab.is_dominated_by(&b));

        // first_exceeding_dimension agrees with is_dominated_by.
        match a.first_exceeding_dimension(&b) {
            None => prop_assert!(a.is_dominated_by(&b)),
            Some((dim, av, bv)) => {
                prop_assert!(!a.is_dominated_by(&b));
                prop_assert_eq!(av, a.get(dim));
                prop_assert_eq!(bv, b.get(dim));
                prop_assert!(av > bv);
            }
        }
    }

    /// Suite 4: `ExactShare` GCD canonicalization, scaling invariance, exact
    /// `u128` cross-multiplication ordering, and zero-denominator rejection.
    #[test]
    fn quota_cap_exact_share_gcd_reduction_total_order_and_zero_pool_rejection(
        n1 in 0_u64..100_000_u64,
        d1 in 1_u64..100_000_u64,
        n2 in 0_u64..100_000_u64,
        d2 in 1_u64..100_000_u64,
        scale in 1_u64..100_u64,
        dim in arb_dim(),
    ) {
        prop_assert_eq!(ExactShare::new(n1, 0), None);
        prop_assert_eq!(
            ExactShare::try_new(n1, 0, dim),
            Err(QuotaCapError::ZeroPoolDimension { dimension: dim })
        );

        let s1 = ExactShare::new(n1, d1).unwrap();
        let s1_scaled = ExactShare::new(n1 * scale, d1 * scale).unwrap();
        prop_assert_eq!(s1, s1_scaled);
        prop_assert_eq!(s1.numerator(), s1_scaled.numerator());
        prop_assert_eq!(s1.denominator(), s1_scaled.denominator());
        prop_assert_eq!(s1.is_zero(), n1 == 0);
        prop_assert_eq!(s1.exceeds_one(), n1 > d1);

        let s2 = ExactShare::new(n2, d2).unwrap();
        let lhs = u128::from(n1) * u128::from(d2);
        let rhs = u128::from(n2) * u128::from(d1);
        prop_assert_eq!(s1.cmp(&s2), lhs.cmp(&rhs));
        if lhs == rhs {
            prop_assert_eq!(s1, s2);
            prop_assert_eq!(s1.cmp(&s2), Ordering::Equal);
        } else {
            prop_assert_ne!(s1, s2);
        }
    }

    /// Suite 5: `ResourceVector::dominant_dimension` and `dominant_share` agree
    /// with the maximum per-dimension `ExactShare` on positive pools, and fail
    /// closed with `ZeroPoolDimension` whenever any pool dimension is zero.
    #[test]
    fn quota_cap_dominant_dimension_and_dominant_share_invariants(
        demand in arb_vec(100_000),
        pool in arb_pos_vec(100_000),
        zero_idx in 0_usize..6_usize,
    ) {
        prop_assert!(pool.all_nonzero());
        let (dom_dim, dom_share) = demand.dominant_dimension(&pool).unwrap();
        prop_assert_eq!(demand.dominant_share(&pool).unwrap(), dom_share);

        let expected_dom = ExactShare::new(demand.get(dom_dim), pool.get(dom_dim)).unwrap();
        prop_assert_eq!(dom_share, expected_dom);
        for dim in ResourceDimension::ALL {
            let share = ExactShare::new(demand.get(dim), pool.get(dim)).unwrap();
            prop_assert!(dom_share >= share);
        }

        // Zeroing any dimension in pool must fail closed with ZeroPoolDimension.
        let mut bad_arr = pool.as_array();
        bad_arr[zero_idx] = 0;
        let bad_pool = ResourceVector::from_array(bad_arr);
        prop_assert!(bad_pool.has_zero_dimension());
        let expected_zero_dim = ResourceDimension::ALL[zero_idx];
        prop_assert_eq!(bad_pool.first_zero_dimension(), Some(expected_zero_dim));
        prop_assert_eq!(
            demand.dominant_dimension(&bad_pool),
            Err(QuotaCapError::ZeroPoolDimension {
                dimension: expected_zero_dim,
            })
        );
    }

    /// Suite 6: `composition_purity::evaluate` preserves strict parent/child
    /// isolation under `Embed` and performs commutative upsert union under
    /// `Integrate`.
    #[test]
    fn composition_purity_embed_isolation_vs_integrate_upsert_algebra(
        parent_impure in any::<bool>(),
        child_impure in any::<bool>(),
        parent_cert in any::<bool>(),
        child_cert in any::<bool>(),
    ) {
        let mut p_names = BTreeSet::from(["layout.self".to_owned()]);
        if parent_impure {
            p_names.insert("time.now".to_owned());
        }
        let mut c_names = BTreeSet::from(["embed.slot".to_owned()]);
        if child_impure {
            c_names.insert("http.fetch".to_owned());
        }
        let mut parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &p_names);
        parent.certified = parent_cert;
        let mut child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &c_names);
        child.certified = child_cert;

        // Embed: parent and child stay strictly separate, direct IPC forbidden.
        let emb = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert!(emb.mode.is_embed());
        prop_assert_eq!(emb.mode.as_str(), "embed");
        prop_assert!(!emb.allow_direct_ipc);
        prop_assert_eq!(emb.unified, None);
        prop_assert_eq!(emb.parent_effective, parent.clone());
        prop_assert_eq!(emb.child_effective, child.clone());

        // Integrate: commutative upsert union, direct IPC allowed.
        let int_pc = evaluate(CompositionMode::Integrate, &parent, &child, &PROVIDER_REGISTRY);
        let int_cp = evaluate(CompositionMode::Integrate, &child, &parent, &PROVIDER_REGISTRY);
        prop_assert!(int_pc.mode.is_integrate());
        prop_assert_eq!(int_pc.mode.as_str(), "integrate");
        prop_assert!(int_pc.allow_direct_ipc);

        let unified = int_pc.unified.unwrap();
        prop_assert_eq!(&unified, &int_cp.unified.unwrap());
        prop_assert_eq!(unified.certified, parent_cert && child_cert);
        prop_assert_eq!(unified.is_pure(), unified.certified && unified.impure.is_empty());
        prop_assert_eq!(unified.total_count(), unified.pure_count() + unified.impure_count());
    }

    /// Suite 7: `check_cross_boundary_call` fails closed with
    /// `ISOLATION_BOUNDARY_VIOLATION` under `Embed` and succeeds under
    /// `Integrate`; wildcard `"*"` and `<unknown>` fail closed in `from_names`.
    #[test]
    fn composition_purity_cross_boundary_refusal_and_wildcard_fail_closed(
        src_app in "[a-z]{2,10}",
        dst_app in "[a-z]{2,10}",
        cap in "[a-z.]{3,16}",
        unknown_cap in "custom\\.[a-z]{3,10}",
    ) {
        let refusal =
            check_cross_boundary_call(CompositionMode::Embed, &src_app, &dst_app, &cap).unwrap_err();
        prop_assert_eq!(refusal.code, ISOLATION_BOUNDARY_VIOLATION);
        prop_assert_eq!(refusal.source_app.as_str(), src_app.as_str());
        prop_assert_eq!(refusal.target_app.as_str(), dst_app.as_str());
        let cap_error = refusal.to_cap_error();
        prop_assert_eq!(
            cap_error.reason().map(String::as_str),
            Some(ISOLATION_BOUNDARY_VIOLATION)
        );
        prop_assert!(
            check_cross_boundary_call(CompositionMode::Integrate, &src_app, &dst_app, &cap).is_ok()
        );

        // Wildcard "*" can never appear pure.
        let wild = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &BTreeSet::from(["*".to_owned()]));
        prop_assert!(!wild.is_pure());
        prop_assert!(!wild.is_empty());

        // Unregistered names fail closed into impure.
        let unreg = CapabilityProfile::from_names(
            &PROVIDER_REGISTRY,
            &BTreeSet::from([unknown_cap.clone()]),
        );
        prop_assert!(!unreg.is_pure());
        prop_assert!(unreg.impure.contains(&unknown_cap));
        prop_assert!(unreg.contains(&unknown_cap));

        // UNKNOWN_CAP_USAGE_KEY clears certified and fails closed.
        let dyn_prof = CapabilityProfile::from_names(
            &PROVIDER_REGISTRY,
            &BTreeSet::from([UNKNOWN_CAP_USAGE_KEY.to_owned()]),
        );
        prop_assert!(!dyn_prof.certified);
        prop_assert!(!dyn_prof.is_pure());
    }

    /// Suite 8: `build_ledgers` creates strictly isolated `CapLedger`s for
    /// `Embed` and a single unified `CapLedger` for `Integrate` bounded by `ceiling`.
    #[test]
    fn composition_purity_build_ledgers_isolation_and_ceiling(
        include_extra in any::<bool>(),
    ) {
        let parent_grants = BTreeSet::from(["time.now".to_owned()]);
        let mut child_grants = BTreeSet::from(["random.u64".to_owned()]);
        if include_extra {
            child_grants.insert("world.info".to_owned());
        }
        let ceiling = BTreeSet::from([
            "time.now".to_owned(),
            "random.u64".to_owned(),
            "world.info".to_owned(),
        ]);

        match build_ledgers(CompositionMode::Embed, &parent_grants, &child_grants, &ceiling) {
            CompositionLedgers::Isolated {
                mut parent,
                mut child,
            } => {
                prop_assert_eq!(parent.decide("time.now"), Decision::Allow);
                prop_assert_eq!(parent.decide("random.u64"), Decision::Deny(CapError::denied()));
                prop_assert_eq!(child.decide("random.u64"), Decision::Allow);
                prop_assert_eq!(child.decide("time.now"), Decision::Deny(CapError::denied()));
            }
            CompositionLedgers::Unified(_) => {
                prop_assert!(false, "Embed must produce Isolated ledgers");
            }
        }

        match build_ledgers(CompositionMode::Integrate, &parent_grants, &child_grants, &ceiling) {
            CompositionLedgers::Unified(mut ledger) => {
                prop_assert_eq!(ledger.decide("time.now"), Decision::Allow);
                prop_assert_eq!(ledger.decide("random.u64"), Decision::Allow);
                let expected_extra = if include_extra {
                    Decision::Allow
                } else {
                    Decision::Deny(CapError::denied())
                };
                prop_assert_eq!(ledger.decide("world.info"), expected_extra);
            }
            CompositionLedgers::Isolated { .. } => {
                prop_assert!(false, "Integrate must produce Unified ledger");
            }
        }
    }

    /// Suite 9: Cross-module composition — lifting `AccountQuotas` into a
    /// `ResourceVector` ceiling, attenuating with `component_min`, and composing
    /// a pure host with an impure embedded child in an agent-majority world.
    #[test]
    fn xmod_agent_majority_quota_cap_and_composition_purity_coordination(
        max_fuel in 1_000_u64..10_000_000_u64,
        max_storage in 1_000_u64..10_000_000_u64,
        max_worlds in 1_u32..32_u32,
        mem_cap in 1_000_u64..10_000_000_u64,
        now in 1_000_u64..50_000_u64,
    ) {
        let mut quotas = AccountQuotas::default();
        quotas.max_fuel_per_second = max_fuel;
        quotas.max_storage_bytes = max_storage;
        quotas.max_worlds = max_worlds;

        let acct_vec = ResourceVector::from_account_quotas(&quotas, mem_cap, 1_000_000, 1_000_000);
        let laptop = ResourceVector::laptop_default();
        let attenuated = acct_vec.component_min(laptop);
        prop_assert!(attenuated.is_dominated_by(&acct_vec));
        prop_assert!(attenuated.is_dominated_by(&laptop));
        prop_assert!(attenuated.all_nonzero());

        // Switching a world to agent-majority profile never alters purity isolation.
        let world = "agent-hub";
        let owner = "drew";
        let registry = make_registry(world, owner, now);
        let mut store = ProfileStore::new(world, owner);
        prop_assert_eq!(
            store.set(&registry, owner, WorldProfile::agent_majority(), now + 1),
            Ok(1)
        );
        prop_assert!(store.profile().agent_majority);

        let pure_host = CapabilityProfile::empty_pure();
        let impure_child = CapabilityProfile::from_names(
            &PROVIDER_REGISTRY,
            &BTreeSet::from(["time.now".to_owned(), "http.fetch".to_owned()]),
        );
        let embedded = evaluate(
            CompositionMode::Embed,
            &pure_host,
            &impure_child,
            &PROVIDER_REGISTRY,
        );
        prop_assert!(embedded.parent_effective.is_pure());
        prop_assert!(!embedded.child_effective.is_pure());
        prop_assert!(!embedded.allow_direct_ipc);

        let integrated = evaluate(
            CompositionMode::Integrate,
            &pure_host,
            &impure_child,
            &PROVIDER_REGISTRY,
        );
        prop_assert!(!integrated.parent_effective.is_pure());
    }
}
