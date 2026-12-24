#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `lease_policy`, `lease_policy::bridges`, and `constitution`
//! (`id-caps` audit batch `20261223-065912z`, Refs #4403, Refs #25105).

use id_caps::constitution::{
    Charter, ConstitutionError, MAX_APPEAL_LEVELS, MAX_PERIOD_MS, MAX_PRE_APPROVAL_REVIEWERS,
    Power, Proposal, Tally, Threshold, ratify,
};
use id_caps::lease_policy::bridges::{
    AGENT_DELEGATION_LEASE_SCOPE_DOMAIN, SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN,
};
use id_caps::lease_policy::{
    LeasePolicyTable, MAX_POLICY_BATCH_SIZE, MAX_POLICY_RENEWAL_DELEGATION_DEPTH,
    MAX_POLICY_TTL_MS, OwnershipScope,
};
use proptest::prelude::*;
use std::collections::BTreeSet;

fn arb_scope() -> impl Strategy<Value = OwnershipScope> {
    (0..OwnershipScope::ALL.len()).prop_map(|idx| OwnershipScope::ALL[idx])
}

fn arb_power() -> impl Strategy<Value = Power> {
    (0..Power::ALL.len()).prop_map(|idx| Power::ALL[idx])
}

proptest! {
    #[test]
    fn ownership_scope_partition_and_domain_roundtrip(scope in arb_scope()) {
        prop_assert_ne!(scope.is_local_non_expiring(), scope.is_lease_eligible());
        prop_assert!(!scope.as_str().is_empty());
        match scope.lease_domain() {
            Some(domain) => {
                prop_assert!(scope.is_lease_eligible());
                prop_assert_eq!(scope.require_lease_domain().ok(), Some(domain));
                prop_assert_eq!(OwnershipScope::from_lease_domain(domain), scope);
            }
            None => {
                prop_assert!(scope.is_local_non_expiring());
                let err = scope.require_lease_domain().expect_err("local scope must fail closed");
                prop_assert!(!err.code().is_empty());
            }
        }
    }

    #[test]
    fn default_lease_policy_table_and_bridge_domains_valid(
        scope in arb_scope(),
        extra_batch in 1usize..64usize,
    ) {
        let table = LeasePolicyTable::default_policy();
        prop_assert!(table.validate().is_ok());
        prop_assert!(MAX_POLICY_TTL_MS > 0);
        prop_assert!(MAX_POLICY_BATCH_SIZE >= 1);
        prop_assert!(MAX_POLICY_RENEWAL_DELEGATION_DEPTH >= 1);

        prop_assert_ne!(
            AGENT_DELEGATION_LEASE_SCOPE_DOMAIN,
            SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN
        );
        prop_assert!(AGENT_DELEGATION_LEASE_SCOPE_DOMAIN.ends_with(b"\0"));
        prop_assert!(SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN.ends_with(b"\0"));

        if let Some(domain) = scope.lease_domain() {
            let policy = table
                .policy_for_scope(scope)
                .expect("lease-eligible scope must resolve to policy");
            prop_assert!(policy.validate(domain).is_ok());
            prop_assert!(policy.recommended_renew_after_ms(policy.default_ttl_ms) <= policy.default_ttl_ms);
            prop_assert!(policy.is_within_renewal_window(0));
            prop_assert!(table.validate_batch_size(domain, 0).is_err());
            prop_assert!(
                table
                    .validate_batch_size(domain, MAX_POLICY_BATCH_SIZE + extra_batch)
                    .is_err()
            );
        } else {
            prop_assert!(table.policy_for_scope(scope).is_err());
        }
    }

    #[test]
    fn constitution_threshold_monotonic_in_approvals_and_rejections(
        quorum in 1u8..=100u8,
        approve_pct in 1u8..=100u8,
        eligible in 1u64..500u64,
        approve in 0u64..500u64,
        reject in 0u64..500u64,
    ) {
        let approve = approve.min(eligible);
        let reject = reject.min(eligible - approve);
        let threshold = Threshold {
            quorum_percent: quorum,
            approve_percent: approve_pct,
        };
        let zero_eligible = Tally {
            eligible: 0,
            approve: 0,
            reject: 0,
        };
        prop_assert!(!threshold.met_by(zero_eligible));

        let base = Tally {
            eligible,
            approve,
            reject,
        };
        if threshold.met_by(base) && approve + reject < eligible {
            let more_approve = Tally {
                eligible,
                approve: approve + 1,
                reject,
            };
            prop_assert!(threshold.met_by(more_approve));
        }
        if !threshold.met_by(base) && approve + reject < eligible {
            let more_reject = Tally {
                eligible,
                approve,
                reject: reject + 1,
            };
            // Adding a rejection can raise quorum, so only assert when quorum was already met.
            if (approve + reject) * 100 >= eligible * u64::from(quorum) {
                prop_assert!(!threshold.met_by(more_reject));
            }
        }
    }

    #[test]
    fn constitution_charter_default_and_amendment_mismatch_invariants(
        power in arb_power(),
        opened_at_ms in 0u64..1_000_000u64,
        now_offset in 0u64..1_000_000u64,
    ) {
        let charter = Charter::default();
        prop_assert!(charter.validate().is_ok());
        let _ = power.authority();
        let _ = charter.threshold_for(power);

        let mismatched_amended = if power == Power::AmendCharter {
            None
        } else {
            Some(Charter::default())
        };
        let proposal = Proposal {
            power,
            opened_at_ms,
            amended: mismatched_amended,
        };
        let tally = Tally {
            eligible: 10,
            approve: 10,
            reject: 0,
        };
        let res = ratify(&charter, &proposal, tally, opened_at_ms + now_offset);
        prop_assert_eq!(res, Err(ConstitutionError::AmendmentMismatch));
    }

    #[test]
    fn constitution_charter_bounds_enforced(
        bad_appeal in (MAX_APPEAL_LEVELS + 1)..=u8::MAX,
        bad_reviewers in (MAX_PRE_APPROVAL_REVIEWERS + 1)..=u8::MAX,
        extra_period in 1u64..10_000u64,
    ) {
        let mut c1 = Charter::default();
        c1.appeal_levels = bad_appeal;
        prop_assert_eq!(c1.validate(), Err(ConstitutionError::BadAppealLevels));

        let mut c2 = Charter::default();
        c2.pre_approval_reviewers = bad_reviewers;
        prop_assert_eq!(c2.validate(), Err(ConstitutionError::BadReviewerCount));

        let mut c3 = Charter::default();
        c3.notice_ms = MAX_PERIOD_MS + extra_period;
        prop_assert!(matches!(c3.validate(), Err(ConstitutionError::PeriodTooLong { .. })), "expected ConstitutionError");

        let names: BTreeSet<&str> = OwnershipScope::ALL.iter().map(|s| s.as_str()).collect();
        prop_assert_eq!(names.len(), OwnershipScope::ALL.len());
    }
}
