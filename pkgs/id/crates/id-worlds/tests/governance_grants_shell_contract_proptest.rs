//! Property-based tests for `shell_contract` and `GovernanceScopes`
//! (`world/core/governance_grants`, `id-worlds` audit wave 46, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::governance::GovernanceScopes;
use id_worlds::shell_contract::{
    Conformance, Phase, SHELL_CONTRACT_JSON, SHELL_CONTRACT_VERSION, ShellContract,
    check_transcript,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn shell_contract_rejects_unknown_frames_and_tracks_violations(
        unknown_type in "unknown_[a-z0-9]{1,12}",
    ) {
        let embedded = ShellContract::embedded().expect("embedded shell contract");
        let parsed = ShellContract::parse(SHELL_CONTRACT_JSON).expect("parse embedded JSON");
        prop_assert_eq!(SHELL_CONTRACT_VERSION, 1);
        prop_assert!(parsed.check_server_frame(&serde_json::json!({ "type": unknown_type })).is_err(), "expected the asserted condition to hold");

        let mut conf = Conformance::new(embedded);
        prop_assert_eq!(conf.phase(), Phase::Opening);
        conf.server(&serde_json::json!({ "type": unknown_type }));
        let count = conf.violations().len();
        prop_assert!(count >= 1);
        let finished = conf.finish();
        prop_assert_eq!(finished.len(), count);
    }

    #[test]
    fn shell_contract_transcript_rejects_non_json_and_accepts_empty(
        garbage in "[a-zA-Z]{1,16}",
    ) {
        let contract = ShellContract::embedded().expect("embedded shell contract");
        let empty = check_transcript(contract, "").expect("empty transcript");
        prop_assert!(empty.is_empty());

        let err = check_transcript(contract, &garbage);
        prop_assert!(err.is_err());
    }

    #[test]
    fn governance_scopes_attenuation_and_intersection_invariants(
        raw_a in any::<u16>(),
        raw_b in any::<u16>(),
    ) {
        let all = GovernanceScopes::all_recognized();
        let mask = all.bits();

        let a = GovernanceScopes::from_bits(raw_a & mask).expect("recognized mask a");
        let b = GovernanceScopes::from_bits(raw_b & mask).expect("recognized mask b");
        prop_assert_eq!(GovernanceScopes::from_bits(a.bits()), Some(a));

        // Intersection is commutative, idempotent, and bounded by both operands.
        let ab = a.intersect(b);
        let ba = b.intersect(a);
        prop_assert_eq!(ab, ba);
        prop_assert_eq!(a.intersect(a), a);
        prop_assert!(a.contains(ab));
        prop_assert!(b.contains(ab));
        prop_assert!(all.contains(a));

        // Any unrecognized bit fails closed.
        let unknown_bits = raw_a & !mask;
        if unknown_bits != 0 {
            prop_assert!(GovernanceScopes::from_bits(raw_a).is_none());
        }

        // Empty scopes can never delegate a non-empty scope set.
        if a != GovernanceScopes::EMPTY {
            prop_assert!(GovernanceScopes::EMPTY.attenuate(a).is_none());
        }
    }
}
