//! Property-based tests for `id_sync::relay_gate` (`AllowlistFrontier`
//! idempotent allow/revoke pruning, group and member counting invariants,
//! cross-group isolation, and `GateRefusal::code` stability).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::relay_gate::{AllowlistFrontier, GateRefusal, MembershipFrontier};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn allowlist_frontier_matches_reference_set_model_and_prunes_empty_groups(
        ops in prop::collection::vec(
            (any::<bool>(), "[a-z]{1,6}", "[a-f0-9]{4,12}"),
            0..=48,
        ),
    ) {
        let mut frontier = AllowlistFrontier::new();
        let mut model: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

        for (is_allow, group, origin) in ops {
            if is_allow {
                frontier.allow(&group, &origin);
                model.entry(group.clone()).or_default().insert(origin.clone());
                prop_assert!(frontier.is_authorized(&origin, &group));
            } else {
                let actual_removed = frontier.revoke(&group, &origin);
                let expected_removed = match model.get_mut(&group) {
                    Some(members) => {
                        let removed = members.remove(&origin);
                        if members.is_empty() {
                            model.remove(&group);
                        }
                        removed
                    }
                    None => false,
                };
                prop_assert_eq!(actual_removed, expected_removed);
                prop_assert!(!frontier.is_authorized(&origin, &group));
            }

            prop_assert_eq!(frontier.group_count(), model.len());
            prop_assert_eq!(frontier.is_empty(), model.is_empty());
            prop_assert_eq!(
                frontier.member_count(&group),
                model.get(&group).map_or(0, BTreeSet::len)
            );
        }

        // Revoking every remaining member must return the frontier to empty.
        for (group, members) in &model {
            for origin in members {
                prop_assert!(frontier.revoke(group, origin));
                // Second revoke is idempotent and returns false.
                prop_assert!(!frontier.revoke(group, origin));
            }
        }
        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);
    }

    #[test]
    fn allowlist_frontier_isolates_distinct_groups_and_origins(
        group_a in "[a-z]{2,8}",
        group_b in "[a-z]{2,8}",
        origin_a in "[a-f0-9]{8,16}",
        origin_b in "[a-f0-9]{8,16}",
    ) {
        prop_assume!(group_a != group_b);
        prop_assume!(origin_a != origin_b);

        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group_a, &origin_a);

        prop_assert!(frontier.is_authorized(&origin_a, &group_a));
        prop_assert!(!frontier.is_authorized(&origin_a, &group_b));
        prop_assert!(!frontier.is_authorized(&origin_b, &group_a));
        prop_assert!(!frontier.is_authorized(&origin_b, &group_b));

        // Duplicate allow does not inflate member or group counts.
        frontier.allow(&group_a, &origin_a);
        prop_assert_eq!(frontier.group_count(), 1);
        prop_assert_eq!(frontier.member_count(&group_a), 1);
        prop_assert_eq!(frontier.member_count(&group_b), 0);
    }

    #[test]
    fn gate_refusal_codes_are_non_empty_snake_case_and_distinct(
        detail_a in "[a-z0-9 ]{0,24}",
        detail_b in "[a-z0-9 ]{0,24}",
        origin in "[a-f0-9]{8,16}",
        group in "[a-z]{2,8}",
    ) {
        let variants = [
            GateRefusal::InvalidEnvelope(detail_a),
            GateRefusal::InvalidChain(detail_b),
            GateRefusal::NotAuthorized { origin, group },
            GateRefusal::Duplicate,
            GateRefusal::AlreadyInChain,
            GateRefusal::CapReached,
        ];
        let mut codes: BTreeSet<&str> = BTreeSet::new();
        for variant in &variants {
            let code = variant.code();
            prop_assert!(!code.is_empty());
            prop_assert!(code
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'));
            codes.insert(code);
        }
        prop_assert_eq!(codes.len(), variants.len());
    }
}
