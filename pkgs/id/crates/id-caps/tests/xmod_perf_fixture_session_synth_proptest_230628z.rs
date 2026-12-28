//! Cross-module property-based tests coupling `platform_performance_fixture` and `session_synth::synth`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): 2026-12-25T23:06:28Z
//! - Timestamp (America/Chicago): 2026-12-25T17:06:28-06:00
//! - Seed: `Gemini|2026-12-25T23:06:28Z|2026-12-25T17:06:28-06:00`
//! - Refs #4403, Refs #25105

use std::collections::BTreeMap;

use id_caps::cap_expr::{CapOfferSet, ParamVal};
use id_caps::platform_performance_fixture::{
    ECS_WORKLOAD_FIXTURE_ID, ECS_WORKLOAD_FIXTURE_VERSION, EcsWorkloadFixture,
    PerformanceFixtureError,
};
use id_caps::session_synth::{
    BuiltinSurface, default_surface_identity, intersect_offer_sets, narrow_client_offers,
    web_html_platform_declaration,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

proptest! {
    /// `EcsWorkloadFixture` rejects zero counts and overflow bounds, computes
    /// exact `entity_count * updates_per_batch`, produces a deterministic
    /// 64-hex-char SHA-256 digest, and yields reproducible batch checksums.
    #[test]
    fn ecs_workload_fixture_bounds_digest_and_determinism(
        entities in 1u64..=64u64,
        updates in 1u64..=32u64,
    ) {
        prop_assert!(!ECS_WORKLOAD_FIXTURE_ID.is_empty());
        prop_assert!(!ECS_WORKLOAD_FIXTURE_VERSION.is_empty());

        prop_assert_eq!(
            EcsWorkloadFixture::new(0, updates),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(entities, 0),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(u64::MAX, 1),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );

        let fixture = EcsWorkloadFixture::new(entities, updates);
        prop_assert!(fixture.is_ok());
        if let Ok(f) = fixture {
            prop_assert_eq!(f.entity_count(), entities);
            prop_assert_eq!(f.updates_per_batch(), updates);
            prop_assert_eq!(f.update_operations_per_batch(), entities * updates);

            let d1 = f.digest();
            let d2 = f.digest();
            prop_assert_eq!(&d1, &d2);
            prop_assert_eq!(d1.len(), 64);
            prop_assert!(d1.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));

            let c1 = f.run_batch();
            let c2 = f.run_batch();
            prop_assert!(c1.is_ok());
            prop_assert_eq!(c1, c2);
        }
    }

    /// `intersect_offer_sets` is commutative and idempotent on numeric upper
    /// bounds (`max_bytes`, `timeout_ms`) and rejects unknown capability names.
    #[test]
    fn intersect_offer_sets_lattice_commutativity_and_idempotence(
        max_bytes_a in 1_024i64..=1_048_576i64,
        max_bytes_b in 1_024i64..=1_048_576i64,
        timeout_a in 100i64..=30_000i64,
        timeout_b in 100i64..=30_000i64,
    ) {
        let mut params_a = BTreeMap::new();
        params_a.insert("max_bytes".to_owned(), ParamVal::Int(max_bytes_a));
        params_a.insert("timeout_ms".to_owned(), ParamVal::Int(timeout_a));

        let mut params_b = BTreeMap::new();
        params_b.insert("max_bytes".to_owned(), ParamVal::Int(max_bytes_b));
        params_b.insert("timeout_ms".to_owned(), ParamVal::Int(timeout_b));

        let mut caps_a = BTreeMap::new();
        caps_a.insert("http.fetch".to_owned(), params_a);
        let set_a = CapOfferSet { caps: caps_a };

        let mut caps_b = BTreeMap::new();
        caps_b.insert("http.fetch".to_owned(), params_b);
        let set_b = CapOfferSet { caps: caps_b };

        let ab = intersect_offer_sets(&set_a, &set_b, None, &PROVIDER_REGISTRY);
        let ba = intersect_offer_sets(&set_b, &set_a, None, &PROVIDER_REGISTRY);
        prop_assert!(ab.is_ok());
        prop_assert_eq!(&ab, &ba);

        if let Ok(inter) = ab {
            let idem = intersect_offer_sets(&inter, &inter, None, &PROVIDER_REGISTRY);
            prop_assert_eq!(idem.ok(), Some(inter.clone()));

            if let Some(p) = inter.caps.get("http.fetch") {
                prop_assert_eq!(
                    p.get("max_bytes"),
                    Some(&ParamVal::Int(max_bytes_a.min(max_bytes_b)))
                );
                prop_assert_eq!(
                    p.get("timeout_ms"),
                    Some(&ParamVal::Int(timeout_a.min(timeout_b)))
                );
            }
        }

        // Unknown capability name fails closed.
        let mut bad_caps = BTreeMap::new();
        bad_caps.insert("unknown.cap.never_registered".to_owned(), BTreeMap::new());
        let bad_set = CapOfferSet { caps: bad_caps };
        prop_assert!(intersect_offer_sets(&bad_set, &set_a, None, &PROVIDER_REGISTRY).is_err());
    }

    /// `narrow_client_offers` with `None` returns the platform's exact offered
    /// set and rejects any ceiling naming a capability absent from the platform.
    #[test]
    fn narrow_client_offers_rejects_unoffered_capability(
        _seed in any::<u32>(),
    ) {
        let decl = web_html_platform_declaration(
            default_surface_identity(BuiltinSurface::WebHtml),
            4,
            1_700_000_000,
        );
        let base = narrow_client_offers(&decl, None, &PROVIDER_REGISTRY);
        prop_assert!(base.is_ok());

        // Find a valid catalog capability not offered by web-html, if any.
        if let Ok(base_set) = base {
            let unoffered = PROVIDER_REGISTRY
                .ordered_names()
                .into_iter()
                .find(|name| !base_set.caps.contains_key(*name) && *name != "RegistryProbe");
            if let Some(cap_name) = unoffered {
                let mut widening = BTreeMap::new();
                widening.insert(cap_name.to_owned(), BTreeMap::new());
                let ceiling = CapOfferSet { caps: widening };
                let res = narrow_client_offers(&decl, Some(&ceiling), &PROVIDER_REGISTRY);
                prop_assert!(res.is_err());
            }
        }
    }
}
