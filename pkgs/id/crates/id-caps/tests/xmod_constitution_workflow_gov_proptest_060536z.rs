//! Cross-module property-based tests for `constitution` × `constitution_workflow` × `governance`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only generic name `Gemini`)
//! - Run UTC: 2026-12-24T06:05:36Z
//! - Run America/Chicago: 2026-12-24T00:05:36-06:00
//! - Seed: Gemini|2026-12-24T06:05:36Z|2026-12-24T00:05:36-06:00

use id_caps::agent_majority::Tally;
use id_caps::constitution::{
    Charter, MAX_APPEAL_LEVELS, MAX_PERIOD_MS, MAX_PRE_APPROVAL_REVIEWERS, Power, Threshold,
};
use id_caps::governance::GovernanceScopes;
use proptest::prelude::*;

proptest! {
    #[test]
    fn governance_scopes_bit_lattice_and_attenuation_laws(
        raw_a in 0u16..=0x03ffu16,
        raw_b in 0u16..=0x03ffu16,
    ) {
        let recognized_mask = GovernanceScopes::all_recognized().bits();
        let a = GovernanceScopes::from_bits(raw_a);
        if (raw_a & !recognized_mask) != 0 {
            prop_assert_eq!(a, None);
        } else {
            prop_assert!(a.is_some());
        }

        if let (Some(sa), Some(sb)) = (
            GovernanceScopes::from_bits(raw_a & recognized_mask),
            GovernanceScopes::from_bits(raw_b & recognized_mask),
        ) {
            // Commutativity and idempotence of union & intersect.
            prop_assert_eq!(sa.union(sb), sb.union(sa));
            prop_assert_eq!(sa.intersect(sb), sb.intersect(sa));
            prop_assert_eq!(sa.union(sa), sa);
            prop_assert_eq!(sa.intersect(sa), sa);

            // Containment & attenuation: attenuating by any subset succeeds and returns that subset.
            let sub = sa.intersect(sb);
            prop_assert!(sa.contains(sub));
            prop_assert_eq!(sa.attenuate(sub), Some(sub));

            // Implied scopes always contain self.
            prop_assert!(sa.implied().contains(sa));
        }
    }

    #[test]
    fn threshold_met_by_is_monotone_in_approvals_and_rejects_invalid_tallies(
        quorum in 1u8..=100u8,
        approve_pct in 51u8..=100u8,
        eligible in 1u32..=200u32,
        approve in 0u32..=200u32,
        reject in 0u32..=200u32,
    ) {
        let threshold = Threshold {
            quorum_percent: quorum,
            approve_percent: approve_pct,
        };
        let tally = Tally {
            approve,
            reject,
            eligible,
        };
        let met = threshold.met_by(tally);
        if approve.saturating_add(reject) > eligible {
            prop_assert!(!met);
        }
        // Adding one more approval (when cast < eligible) cannot flip met from true to false.
        if met && approve.saturating_add(reject) < eligible {
            let boosted = Tally {
                approve: approve + 1,
                reject,
                eligible,
            };
            prop_assert!(threshold.met_by(boosted));
        }
    }
}

#[test]
fn charter_defaults_and_governance_roles_are_consistent() {
    let charter = Charter::default();
    assert_eq!(charter, Charter::default());
    assert_eq!(Power::ALL.len(), 18);
    assert!(MAX_PERIOD_MS > 0);
    assert!(MAX_APPEAL_LEVELS >= 1);
    assert!(MAX_PRE_APPROVAL_REVIEWERS >= 1);
    assert_eq!(
        GovernanceScopes::from_role("moderator"),
        Some(GovernanceScopes::MODERATION)
    );
    assert_eq!(GovernanceScopes::from_role("unknown-role"), None);
    assert_eq!(
        GovernanceScopes::EMPTY.attenuate(GovernanceScopes::EMPTY),
        Some(GovernanceScopes::EMPTY)
    );
}
