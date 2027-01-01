//! Cross-module property-based tests for `query_policy`, `world_powers`,
//! and `app_level` (`Refs #20785`, `Refs #4403`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeSet, HashMap};

use id_caps::app_level::{
    AppLevel, DeclaredLevel, InputClass, check_declared, derive_level, embed_levels,
    integrate_levels,
};
use id_caps::query_policy::{ClassifiedQueryContext, QueryOrigin, QuerySensitivity};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

fn arb_sensitivity() -> impl Strategy<Value = QuerySensitivity> {
    prop_oneof![
        Just(QuerySensitivity::S0),
        Just(QuerySensitivity::S1),
        Just(QuerySensitivity::S2),
        Just(QuerySensitivity::S3),
    ]
}

fn arb_origin() -> impl Strategy<Value = QueryOrigin> {
    prop_oneof![Just(QueryOrigin::Local), Just(QueryOrigin::Remote)]
}

fn arb_input_classes() -> impl Strategy<Value = BTreeSet<InputClass>> {
    let all = [
        InputClass::Declared,
        InputClass::Journal,
        InputClass::GraphSnapshot,
        InputClass::ExternalCaptures,
        InputClass::PhaseRecords,
    ];
    (0_u8..=31_u8).prop_map(move |mask| {
        all.iter()
            .enumerate()
            .filter(|(i, _)| (mask & (1_u8 << i)) != 0)
            .map(|(_, c)| *c)
            .collect()
    })
}

proptest! {
    #[test]
    fn prop_query_policy_sensitivity_origin_and_default_s2_fail_closed(
        graph_byte in 1_u8..=254_u8,
        label in prop::option::of(arb_sensitivity()),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
    ) {
        let g = LogicalGraphId::new([graph_byte; 32]);
        let mut map = HashMap::new();
        if let Some(s) = label {
            map.insert(g, s);
        }
        let ctx = ClassifiedQueryContext::new(&map, clearance, origin);

        // Missing classification defaults to S2 (Confidential), never S0 (Public).
        let eff = ctx.effective_sensitivity(&g);
        prop_assert_eq!(eff, label.unwrap_or(QuerySensitivity::S2));

        // S3 is never allowed on Remote origin; Local allows all sensitivities.
        prop_assert_eq!(
            eff.allows_origin(origin),
            !(origin.is_remote() && eff.is_restricted())
        );
        prop_assert_eq!(
            ctx.permits_classification(&g),
            clearance >= eff && eff.allows_origin(origin)
        );
    }

    #[test]
    fn prop_world_powers_bits_names_lattice_and_scope_implication(
        raw_a in any::<u16>(),
        raw_b in any::<u16>(),
        custom_tag in "[a-z][a-z0-9-]{1,10}",
    ) {
        let mask = WorldPowers::all_recognized().bits();
        if (raw_a & !mask) != 0 {
            prop_assert!(WorldPowers::from_bits(raw_a).is_none());
        } else {
            let p = WorldPowers::from_bits(raw_a).expect("recognized bits parse");
            prop_assert_eq!(p.bits(), raw_a);
            let names: Vec<&str> = p.names().collect();
            prop_assert_eq!(WorldPowers::from_names(names), Some(p));
        }

        let a = WorldPowers::from_bits(raw_a & mask).expect("masked a");
        let b = WorldPowers::from_bits(raw_b & mask).expect("masked b");

        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert_eq!(a.difference(a), WorldPowers::EMPTY);
        prop_assert_eq!(a.is_empty(), a.count() == 0);

        // Scope implication rules.
        prop_assert!(WorldPowers::implied_by(WorldScopes::BUILDER).contains(WorldPowers::INSTALL));
        let mod_implied = WorldPowers::implied_by(WorldScopes::MODERATOR);
        prop_assert!(mod_implied.contains(WorldPowers::REVOKE));
        prop_assert!(mod_implied.contains(WorldPowers::BOOT));
        prop_assert!(mod_implied.contains(WorldPowers::MUTE));

        // Reserved muted tag requires MUTE; any other tag requires TAG.
        prop_assert_eq!(power_to_change_tag(MUTED_TAG), WorldPowers::MUTE);
        if custom_tag != MUTED_TAG {
            prop_assert_eq!(power_to_change_tag(&custom_tag), WorldPowers::TAG);
        }
    }

    #[test]
    fn prop_app_level_union_covers_and_uncertified_never_covered(
        classes_a in arb_input_classes(),
        classes_b in arb_input_classes(),
        outward_a in any::<bool>(),
        outward_b in any::<bool>(),
        cert_a in any::<bool>(),
        cert_b in any::<bool>(),
    ) {
        let a = AppLevel {
            classes: classes_a.clone(),
            outward: outward_a,
            certified: cert_a,
        };
        let b = AppLevel {
            classes: classes_b,
            outward: outward_b,
            certified: cert_b,
        };

        prop_assert_eq!(a.rank().is_some(), cert_a);
        prop_assert_eq!(a.union(&b), b.union(&a));
        prop_assert_eq!(a.union(&b).certified, cert_a && cert_b);
        prop_assert_eq!(integrate_levels(&a, &b), a.union(&b));

        // Uncertified derived level is never covered by any declaration.
        let decl = DeclaredLevel {
            classes: classes_a,
            outward: outward_a,
        };
        if !cert_a {
            prop_assert!(!decl.as_level().covers(&a));
            prop_assert!(check_declared(&decl, &a).is_err());
        } else {
            prop_assert!(decl.as_level().covers(&a));
            prop_assert!(check_declared(&decl, &a).is_ok());
        }
    }

    #[test]
    fn prop_app_level_embed_preserves_host_and_slot_certification(
        slot_certs in prop::collection::vec(any::<bool>(), 0..5),
    ) {
        let host = AppLevel::pure();
        let slots: Vec<AppLevel> = slot_certs
            .iter()
            .map(|&c| AppLevel {
                classes: BTreeSet::new(),
                outward: false,
                certified: c,
            })
            .collect();
        let emb = embed_levels(host, slots);
        prop_assert_eq!(emb.rank_vector().len(), 1 + slot_certs.len());
        prop_assert_eq!(emb.all_certified(), slot_certs.iter().all(|&c| c));
    }

    #[test]
    fn prop_xmod_world_powers_app_level_and_classified_query_gate(
        graph_byte in 1_u8..=254_u8,
        grant_bits in any::<u16>(),
        include_chat in any::<bool>(),
    ) {
        // Derive AppLevel from certified UsedCaps and check against matching DeclaredLevel.
        let mut caps = BTreeSet::from(["world.info".to_owned()]);
        if include_chat {
            caps.insert("chat.say".to_owned());
        }
        // Certified records are sealed (#25003): `UsedCaps::new` refuses
        // `certified = true` and `new_analyzer` is crate-private, so restore
        // a certified record through the public `parse_record` boundary.
        let used_json: Vec<String> = caps.iter().map(|s| format!("\"{s}\"")).collect();
        let text = format!(
            "{{\"v\":1,\"subject\":\"worlds/fixture\",\"used\":[{}],\"certified\":true,\"entry_points\":[\"Main.main\"],\"scope\":\"whole-world\"}}",
            used_json.join(",")
        );
        let (_subject, scan) = UsedCaps::parse_record(&text).expect("valid scan");
        let derived = derive_level(&scan, &PROVIDER_REGISTRY);
        prop_assert!(derived.certified);
        let declared = DeclaredLevel {
            classes: derived.classes.clone(),
            outward: derived.outward,
        };
        prop_assert!(check_declared(&declared, &derived).is_ok());

        // Effective WorldPowers always contains both scope-implied and directly granted powers.
        let direct = WorldPowers::from_bits(grant_bits & WorldPowers::all_recognized().bits())
            .expect("masked powers");
        let eff = WorldPowers::effective(WorldScopes::BUILDER, direct);
        prop_assert!(eff.contains(WorldPowers::INSTALL));
        prop_assert!(eff.contains(direct));

        // ClassifiedQueryContext always blocks Remote S3 reads even at S3 clearance.
        let g = LogicalGraphId::new([graph_byte; 32]);
        let mut map = HashMap::new();
        map.insert(g, QuerySensitivity::S3);
        let remote_ctx = ClassifiedQueryContext::new(&map, QuerySensitivity::S3, QueryOrigin::Remote);
        let local_ctx = ClassifiedQueryContext::new(&map, QuerySensitivity::S3, QueryOrigin::Local);
        prop_assert!(!remote_ctx.permits_classification(&g));
        prop_assert!(local_ctx.permits_classification(&g));
    }
}
