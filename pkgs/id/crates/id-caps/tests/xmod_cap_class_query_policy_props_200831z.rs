//! Property-based tests for [`id_caps::cap_class`] and
//! [`id_caps::query_policy`].
//!
//! Additive cross-module audit suite (Run 179 / `200831z`) covering:
//! - `CAP_CLASSES` table lookup consistency, predicate invariants, and
//!   fail-closed resolution to `UNKNOWN_CAP_CLASS` for unknown class ids and
//!   unregistered provider names (no prefix guessing);
//! - `QuerySensitivity` total order, default-to-`S2`, and `S3` remote
//!   withholding across `QueryOrigin`;
//! - `ClassifiedQueryContext` monotonicity and unlabeled-graph `S2` default;
//! - `ClassifiedGraphPolicy` deny-wins composition, `LowDisclosure` invariant,
//!   and insertion-order-independent SHA-256 `authority_generation`.

use std::collections::{HashMap, HashSet};

use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class,
    is_known_cap_class, resolve_cap_class,
};
use id_caps::query_policy::{
    ClassifiedGraphPolicy, ClassifiedQueryContext, QueryOrigin, QuerySensitivity,
};
use id_caps::world_caps::{CATALOG, PROVIDER_REGISTRY};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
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

fn graph_id(byte: u8) -> LogicalGraphId {
    LogicalGraphId::new([byte; 32])
}

#[derive(Debug)]
struct StaticAuthority {
    allowed: HashSet<LogicalGraphId>,
    generation: u64,
    profile: DisclosureProfile,
}

impl GraphReadPolicy for StaticAuthority {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.allowed.contains(graph)
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.profile
    }
}

proptest! {
    #[test]
    fn cap_class_table_uniqueness_lookup_and_predicates(
        idx in 0_usize..100_usize,
    ) {
        prop_assert!(CAP_CLASS_TABLE_VERSION >= 3);
        prop_assert!(!CAP_CLASSES.is_empty());

        let slot = idx % CAP_CLASSES.len();
        if let Some(entry) = CAP_CLASSES.get(slot) {
            prop_assert_eq!(cap_class(entry.id), Some(entry));
            prop_assert_eq!(resolve_cap_class(entry.id), entry);
            prop_assert!(is_known_cap_class(entry.id));
            prop_assert_eq!(entry.is_none(), entry.id == CLASS_NONE);
            prop_assert_eq!(entry.is_unknown(), entry.id == CLASS_UNKNOWN);
            prop_assert_eq!(entry.is_reserved(), entry.reserved);
            prop_assert_eq!(entry.disclosing(), !entry.is_none());
            if entry.disclosing() {
                prop_assert!(entry.message.is_some());
            } else {
                prop_assert!(entry.message.is_none());
            }
        }
    }

    #[test]
    fn cap_class_unknown_ids_fail_closed(
        raw in "[a-z0-9._ -]{0,24}",
        suffix in "[a-z0-9]{1,8}",
    ) {
        let spoofed = format!("chat.read.{suffix}");
        for candidate in [raw.as_str(), spoofed.as_str()] {
            let known = CAP_CLASSES.iter().any(|c| c.id == candidate);
            prop_assert_eq!(is_known_cap_class(candidate), known);
            if !known {
                prop_assert_eq!(cap_class(candidate), None);
                let resolved = resolve_cap_class(candidate);
                prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
                prop_assert!(resolved.is_unknown());
                prop_assert!(resolved.disclosing());
                prop_assert!(!resolved.is_none());
                prop_assert!(!resolved.is_reserved());
            }
        }
    }

    #[test]
    fn provider_registry_class_for_name_fail_closed_and_catalog_coverage(
        idx in 0_usize..200_usize,
        unknown_suffix in "[a-z0-9]{1,10}",
    ) {
        if !CATALOG.is_empty() {
            let slot = idx % CATALOG.len();
            if let Some(name) = CATALOG.get(slot) {
                let via_registry = PROVIDER_REGISTRY.class_for_name(name);
                let via_manifest = PROVIDER_REGISTRY
                    .get(name)
                    .map_or(&UNKNOWN_CAP_CLASS, |m| m.cap_class());
                prop_assert_eq!(via_registry, via_manifest);
                prop_assert!(is_known_cap_class(via_registry.id));
            }
        }

        let unregistered = format!("unregistered.cap.{unknown_suffix}");
        prop_assert!(PROVIDER_REGISTRY.get(&unregistered).is_none());
        let resolved = PROVIDER_REGISTRY.class_for_name(&unregistered);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert!(resolved.disclosing());
        prop_assert!(resolved.is_unknown());
    }

    #[test]
    fn query_sensitivity_total_order_and_origin_withholding(
        s1 in arb_sensitivity(),
        s2 in arb_sensitivity(),
        s3 in arb_sensitivity(),
        origin in arb_origin(),
    ) {
        prop_assert_eq!(QuerySensitivity::default(), QuerySensitivity::S2);
        prop_assert!(QuerySensitivity::S0 < QuerySensitivity::S1);
        prop_assert!(QuerySensitivity::S1 < QuerySensitivity::S2);
        prop_assert!(QuerySensitivity::S2 < QuerySensitivity::S3);

        prop_assert_eq!(s1.is_public(), s1 == QuerySensitivity::S0);
        prop_assert_eq!(s1.is_restricted(), s1 == QuerySensitivity::S3);
        prop_assert_ne!(origin.is_local(), origin.is_remote());

        let expected_allowed = !(origin == QueryOrigin::Remote && s1 == QuerySensitivity::S3);
        prop_assert_eq!(s1.allows_origin(origin), expected_allowed);

        // Transitivity of sensitivity ordering.
        if s1 <= s2 && s2 <= s3 {
            prop_assert!(s1 <= s3);
        }
    }

    #[test]
    fn classified_query_context_default_s2_and_permits_classification(
        entries in prop::collection::vec((1_u8..=30_u8, arb_sensitivity()), 0..12),
        target_byte in 1_u8..=40_u8,
        clearance in arb_sensitivity(),
        higher_clearance in arb_sensitivity(),
        origin in arb_origin(),
    ) {
        let mut catalogue: HashMap<LogicalGraphId, QuerySensitivity> = HashMap::new();
        for (b, s) in entries {
            catalogue.insert(graph_id(b), s);
        }
        let target = graph_id(target_byte);
        let ctx = ClassifiedQueryContext::new(&catalogue, clearance, origin);

        prop_assert_eq!(ctx.clearance(), clearance);
        prop_assert_eq!(ctx.origin(), origin);

        let expected_level = catalogue
            .get(&target)
            .copied()
            .unwrap_or(QuerySensitivity::S2);
        prop_assert_eq!(ctx.effective_sensitivity(&target), expected_level);

        let expected_permit = expected_level <= clearance && expected_level.allows_origin(origin);
        prop_assert_eq!(ctx.permits_classification(&target), expected_permit);

        // Raising clearance never revokes an already-permitted classification.
        if higher_clearance >= clearance {
            let wider = ClassifiedQueryContext::new(&catalogue, higher_clearance, origin);
            if ctx.permits_classification(&target) {
                prop_assert!(wider.permits_classification(&target));
            }
        }

        // Switching from Local to Remote never grants new access.
        let local_ctx = ClassifiedQueryContext::new(&catalogue, clearance, QueryOrigin::Local);
        let remote_ctx = ClassifiedQueryContext::new(&catalogue, clearance, QueryOrigin::Remote);
        if remote_ctx.permits_classification(&target) {
            prop_assert!(local_ctx.permits_classification(&target));
        }
        if expected_level == QuerySensitivity::S3 {
            prop_assert!(!remote_ctx.permits_classification(&target));
        }
    }

    #[test]
    fn classified_graph_policy_deny_wins_and_low_disclosure(
        allowed_bytes in prop::collection::vec(1_u8..=25_u8, 0..12),
        entries in prop::collection::vec((1_u8..=25_u8, arb_sensitivity()), 0..12),
        target_byte in 1_u8..=30_u8,
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        auth_gen in any::<u64>(),
    ) {
        let allowed: HashSet<LogicalGraphId> = allowed_bytes.into_iter().map(graph_id).collect();
        let mut catalogue: HashMap<LogicalGraphId, QuerySensitivity> = HashMap::new();
        for (b, s) in entries {
            catalogue.insert(graph_id(b), s);
        }

        let authority = StaticAuthority {
            allowed,
            generation: auth_gen,
            profile: DisclosureProfile::LowDisclosure,
        };
        let policy = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &catalogue,
            clearance,
            origin,
        };
        let ctx = ClassifiedQueryContext::new(&catalogue, clearance, origin);
        let target = graph_id(target_byte);

        let auth_allows = authority.may_read(&target);
        let class_allows = ctx.permits_classification(&target);
        prop_assert_eq!(policy.may_read(&target), auth_allows && class_allows);
        prop_assert_eq!(policy.disclosure_profile(), DisclosureProfile::LowDisclosure);
    }

    #[test]
    fn classified_graph_policy_authority_generation_order_independence_and_sensitivity(
        raw_entries in prop::collection::vec((1_u8..=50_u8, arb_sensitivity()), 1..15),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        auth_gen in any::<u64>(),
    ) {
        // Deduplicate keys so forward and reversed insertion order represent the same map.
        let mut unique_pairs: Vec<(u8, QuerySensitivity)> = Vec::new();
        let mut seen = HashSet::new();
        for (b, s) in raw_entries {
            if seen.insert(b) {
                unique_pairs.push((b, s));
            }
        }

        let mut map_fwd: HashMap<LogicalGraphId, QuerySensitivity> = HashMap::new();
        for &(b, s) in &unique_pairs {
            map_fwd.insert(graph_id(b), s);
        }
        let mut map_rev: HashMap<LogicalGraphId, QuerySensitivity> = HashMap::new();
        for &(b, s) in unique_pairs.iter().rev() {
            map_rev.insert(graph_id(b), s);
        }

        let auth_a = StaticAuthority {
            allowed: HashSet::new(),
            generation: auth_gen,
            profile: DisclosureProfile::LowDisclosure,
        };
        let policy_fwd = ClassifiedGraphPolicy {
            authority: &auth_a,
            classifications: &map_fwd,
            clearance,
            origin,
        };
        let policy_rev = ClassifiedGraphPolicy {
            authority: &auth_a,
            classifications: &map_rev,
            clearance,
            origin,
        };
        let g_fwd = policy_fwd.authority_generation();
        prop_assert_eq!(g_fwd, policy_rev.authority_generation());

        // Flipping origin must change authority_generation.
        let other_origin = match origin {
            QueryOrigin::Local => QueryOrigin::Remote,
            QueryOrigin::Remote => QueryOrigin::Local,
        };
        let policy_other_origin = ClassifiedGraphPolicy {
            authority: &auth_a,
            classifications: &map_fwd,
            clearance,
            origin: other_origin,
        };
        prop_assert_ne!(g_fwd, policy_other_origin.authority_generation());

        // Changing underlying authority_generation must change composed generation.
        let auth_b = StaticAuthority {
            allowed: HashSet::new(),
            generation: auth_gen.wrapping_add(1),
            profile: DisclosureProfile::LowDisclosure,
        };
        let policy_other_auth = ClassifiedGraphPolicy {
            authority: &auth_b,
            classifications: &map_fwd,
            clearance,
            origin,
        };
        prop_assert_ne!(g_fwd, policy_other_auth.authority_generation());

        // Reclassifying one entry must change composed generation.
        if let Some(&(first_b, first_s)) = unique_pairs.first() {
            let mut map_reclass = map_fwd.clone();
            let next_s = match first_s {
                QuerySensitivity::S0 => QuerySensitivity::S1,
                QuerySensitivity::S1 => QuerySensitivity::S2,
                QuerySensitivity::S2 => QuerySensitivity::S3,
                QuerySensitivity::S3 => QuerySensitivity::S0,
            };
            map_reclass.insert(graph_id(first_b), next_s);
            let policy_reclass = ClassifiedGraphPolicy {
                authority: &auth_a,
                classifications: &map_reclass,
                clearance,
                origin,
            };
            prop_assert_ne!(g_fwd, policy_reclass.authority_generation());
        }
    }

    #[test]
    fn cross_module_cap_class_disclosure_and_classified_policy_composition(
        unknown_cap_suffix in "[a-z0-9]{1,8}",
        graph_byte in 1_u8..=200_u8,
        origin in arb_origin(),
    ) {
        // Missing capability metadata fails closed to disclosing UNKNOWN_CAP_CLASS.
        let unknown_cap = format!("future.provider.{unknown_cap_suffix}");
        let class = PROVIDER_REGISTRY.class_for_name(&unknown_cap);
        prop_assert_eq!(class, &UNKNOWN_CAP_CLASS);
        prop_assert!(class.disclosing());

        // Missing graph classification fails closed to S2 (withheld from S0/S1 clearances)
        // and always enforces LowDisclosure.
        let empty_catalogue: HashMap<LogicalGraphId, QuerySensitivity> = HashMap::new();
        let target = graph_id(graph_byte);
        let mut allowed = HashSet::new();
        allowed.insert(target);
        let authority = StaticAuthority {
            allowed,
            generation: 42,
            profile: DisclosureProfile::LowDisclosure,
        };
        let low_clearance_policy = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &empty_catalogue,
            clearance: QuerySensitivity::S1,
            origin,
        };
        prop_assert!(!low_clearance_policy.may_read(&target));
        prop_assert_eq!(
            low_clearance_policy.disclosure_profile(),
            DisclosureProfile::LowDisclosure
        );
    }
}
