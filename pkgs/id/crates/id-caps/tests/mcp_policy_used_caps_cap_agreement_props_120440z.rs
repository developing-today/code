//! Property-based tests for `mcp_policy`, `used_caps`, and `cap_agreement`.
//!
//! Covers `CeilingLeg` Display/parse round-trips and `AuditLog` hash-chain
//! verification; `UsedCaps` sealed-certification guard, JSON record round-trips,
//! and declaration pairing; and `cap_agreement::compare_param` lattice direction
//! anti-symmetry and fail-closed `Sideways` invariants.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::cap_agreement::{ParamChangeDirection, compare_param};
use id_caps::cap_expr::ParamVal;
use id_caps::mcp_policy::{AuditLog, CeilingLeg, Quota};
use id_caps::used_caps::UsedCaps;
use proptest::prelude::*;

proptest! {
    #[test]
    fn mcp_policy_ceiling_leg_round_trip_and_audit_log_empty_verify(
        tool in "[a-z][a-z0-9._-]{1,20}",
        world in "[a-z][a-z0-9_-]{1,20}",
        class_name in "[a-z][a-z0-9_-]{1,20}",
        program in "[a-z][a-z0-9_-]{1,20}",
        host_seed in any::<[u8; 32]>(),
    ) {
        let legs = [
            CeilingLeg::Tool(tool),
            CeilingLeg::World(world),
            CeilingLeg::ObjectClass(class_name),
            CeilingLeg::ClassNotEstablished,
            CeilingLeg::Program(program),
            CeilingLeg::NoProgram,
        ];
        for leg in legs {
            let rendered = leg.to_string();
            prop_assert_eq!(CeilingLeg::from_detail(&rendered), Some(leg));
        }
        prop_assert_eq!(CeilingLeg::from_detail("unrelated detail message"), None);

        let q = Quota::zero();
        prop_assert_eq!(q.frames, 0);
        prop_assert_eq!(q.tool_calls, 0);
        prop_assert_eq!(q.program_invocations, 0);

        let log = AuditLog::new(SigningKey::from_bytes(&host_seed));
        prop_assert!(log.events().is_empty());
        prop_assert_eq!(log.verify(), Ok(()));
    }

    #[test]
    fn used_caps_sealed_certification_record_round_trip_and_pairing(
        subject in "[a-z][a-z0-9_.-]{1,24}",
        entry_point in "[a-z][a-z0-9_-]{1,16}\\.wasm",
        partial in any::<bool>(),
    ) {
        let used_set = BTreeSet::from(["kv.get".to_owned()]);
        let entries = BTreeSet::from([entry_point]);

        // Public constructor refuses certified = true (#25003).
        prop_assert!(UsedCaps::new(
            used_set.clone(),
            true,
            entries.clone(),
            false,
            BTreeSet::new(),
        ).is_err());

        // Empty entry_points is refused.
        prop_assert!(UsedCaps::new(
            used_set.clone(),
            false,
            BTreeSet::new(),
            partial,
            BTreeSet::new(),
        ).is_err());

        // Valid uncertified record round-trips identically through to_record_string / parse_record.
        let caps = UsedCaps::new(used_set, false, entries, partial, BTreeSet::new()).unwrap();
        let serialized = caps.to_record_string(&subject);
        let (parsed_subject, parsed_caps) = UsedCaps::parse_record(&serialized).unwrap();
        prop_assert_eq!(parsed_subject, subject);
        prop_assert_eq!(parsed_caps, caps.clone());

        // Uncertified pairing reports under_declared and suppresses over_declared (None).
        let declared_empty = BTreeSet::new();
        let pairing = caps.pair_with_declared(&declared_empty);
        prop_assert!(pairing.under_declared.contains("kv.get"));
        prop_assert_eq!(pairing.over_declared, None);
        prop_assert!(!pairing.unknown_use);
    }

    #[test]
    fn cap_agreement_compare_param_lattice_invariants(
        a in 1i64..100_000i64,
        b in 1i64..100_000i64,
        unknown_cap in "[a-z]{4,10}\\.[a-z]{4,10}",
        unknown_key in "[a-z_]{4,12}",
    ) {
        let va = ParamVal::Int(a);
        let vb = ParamVal::Int(b);

        // Upper-bound integer parameter (`http.fetch` `max_bytes`): smaller is narrower, larger is wider.
        let dir_upper = compare_param("http.fetch", "max_bytes", Some(&va), Some(&vb));
        match a.cmp(&b) {
            std::cmp::Ordering::Equal => prop_assert_eq!(dir_upper, ParamChangeDirection::Unchanged),
            std::cmp::Ordering::Greater => prop_assert_eq!(dir_upper, ParamChangeDirection::Narrowed),
            std::cmp::Ordering::Less => prop_assert_eq!(dir_upper, ParamChangeDirection::Widened),
        }

        // Anti-symmetry: swapping before/after flips Narrowed <-> Widened.
        let rev_upper = compare_param("http.fetch", "max_bytes", Some(&vb), Some(&va));
        match dir_upper {
            ParamChangeDirection::Unchanged => prop_assert_eq!(rev_upper, ParamChangeDirection::Unchanged),
            ParamChangeDirection::Narrowed => prop_assert_eq!(rev_upper, ParamChangeDirection::Widened),
            ParamChangeDirection::Widened => prop_assert_eq!(rev_upper, ParamChangeDirection::Narrowed),
            ParamChangeDirection::Sideways => prop_assert_eq!(rev_upper, ParamChangeDirection::Sideways),
        }

        // Lower-bound integer parameter (`time.tick` `min_interval_ms`): larger is narrower, smaller is wider.
        let dir_lower = compare_param("time.tick", "min_interval_ms", Some(&va), Some(&vb));
        match a.cmp(&b) {
            std::cmp::Ordering::Equal => prop_assert_eq!(dir_lower, ParamChangeDirection::Unchanged),
            std::cmp::Ordering::Less => prop_assert_eq!(dir_lower, ParamChangeDirection::Narrowed),
            std::cmp::Ordering::Greater => prop_assert_eq!(dir_lower, ParamChangeDirection::Widened),
        }

        // Unknown cap/key with differing values fails closed to Sideways.
        if a != b {
            prop_assert_eq!(
                compare_param(&format!("unknown.{unknown_cap}"), &unknown_key, Some(&va), Some(&vb)),
                ParamChangeDirection::Sideways
            );
        }
    }
}
