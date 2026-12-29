#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Property-based tests for `governance` and `roc_cap_req` (`id-caps`, 183240z).
//! Refs #4403, #25105.

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc};
use id_caps::cap_profile::CapName;
use id_caps::governance::GovernanceScopes;
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result, request_tag_name,
    result_tag_name,
};
use id_caps::world_caps::PurityLevel;
use proptest::prelude::*;

fn req_doc(caps: &[&str]) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(caps.iter().map(|c| CapExpr::atom(*c)).collect()),
        optional: Vec::new(),
    }
}

proptest! {
    #[test]
    fn governance_scopes_bitmask_lattice_and_attenuation_invariants(
        raw_a in any::<u16>(),
        raw_b in any::<u16>(),
    ) {
        let mask = GovernanceScopes::all_recognized().bits();
        let a_bits = raw_a & mask;
        let b_bits = raw_b & mask;
        let a = GovernanceScopes::from_bits(a_bits).unwrap();
        let b = GovernanceScopes::from_bits(b_bits).unwrap();

        prop_assert_eq!(a.bits(), a_bits);
        // Any bit outside all_recognized() is rejected fail-closed.
        if (raw_a & !mask) != 0 {
            prop_assert_eq!(GovernanceScopes::from_bits(raw_a), None);
        }

        // Union and intersect form a commutative, idempotent lattice.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));

        // Implied closure is monotonic and idempotent.
        let imp = a.implied();
        prop_assert!(imp.contains(a));
        prop_assert_eq!(imp.implied(), imp);

        // Attenuation never widens beyond implied(a); under the current
        // governance contract it succeeds for subsets of a exactly when
        // the holder carries DELEGATE (governance.rs attenuate).
        let sub = a.intersect(b);
        if a.contains(GovernanceScopes::DELEGATE) {
            prop_assert_eq!(a.attenuate(sub), Some(sub));
        } else {
            prop_assert_eq!(a.attenuate(sub), None);
        }
        if let Some(att) = a.attenuate(b) {
            prop_assert!(a.implied().contains(att));
            prop_assert_eq!(att, b);
        }

        // Moderator role constant and SUCCEED predicate consistency.
        prop_assert_eq!(GovernanceScopes::from_role("moderator"), Some(GovernanceScopes::MODERATION));
        prop_assert_eq!(GovernanceScopes::from_role("unknown_role"), None);
        prop_assert_eq!(a.is_successor(), a.contains(GovernanceScopes::SUCCEED));
        prop_assert_eq!(
            a.is_moderator(),
            a.implied().contains(GovernanceScopes::MODERATION)
        );
        prop_assert_eq!(GovernanceScopes::from_names(["nonexistent_scope"]), None);
    }

    #[test]
    fn roc_cap_req_pure_empty_and_scalar_generation_invariants(
        include_time in any::<bool>(),
        include_rand in any::<bool>(),
    ) {
        // Pure empty profile omits capability modules cleanly; non-pure empty fails closed.
        let empty = req_doc(&[]);
        prop_assert_eq!(generate_cap_req(&empty, PurityLevel::L1Pure).unwrap(), "");
        prop_assert_eq!(generate_cap_result(&empty, PurityLevel::L1Pure).unwrap(), "");
        prop_assert!(compose_capability_declarations(&empty, PurityLevel::L1Pure).unwrap().is_none());
        prop_assert!(generate_cap_req(&empty, PurityLevel::UnscopedImpure).is_err());
        prop_assert!(compose_capability_declarations(&empty, PurityLevel::UnscopedImpure).is_err());

        let mut caps = Vec::new();
        if include_time {
            caps.push("time.now");
        }
        if include_rand {
            caps.push("random.u64");
        }
        if !caps.is_empty() {
            let doc = req_doc(&caps);
            // Non-empty impure caps cannot compose under L1Pure.
            prop_assert!(compose_capability_declarations(&doc, PurityLevel::L1Pure).is_err());

            let decls = compose_capability_declarations(&doc, PurityLevel::UnscopedImpure)
                .unwrap()
                .unwrap();
            for name in &caps {
                let cap_name = CapName::parse(name).unwrap();
                prop_assert!(decls.has_request_tag(cap_name));
                prop_assert!(decls.has_result_tag(cap_name));
                prop_assert!(decls.cap_req.contains(&request_tag_name(cap_name)));
                prop_assert!(decls.cap_result.contains(&result_tag_name(cap_name)));
            }
            // Request and result tag names are distinct and deterministic.
            let t = CapName::parse("time.now").unwrap();
            prop_assert_ne!(request_tag_name(t), result_tag_name(t));
        }
    }
}
