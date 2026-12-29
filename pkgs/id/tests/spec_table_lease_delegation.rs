#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test tables for `id_core::lease_delegation`.
//!
//! Covers `RenewalDelegation::grant` validation (principals, self-delegation,
//! empty set, ownership, liveness, renewability), scoped `renew` / `renew_all`
//! enforcement, and automatic lapse when the delegation capability expires.

use id_core::lease::{LeaseDomain, LeaseError, LeaseId, LeasePolicy, LeaseTable};
use id_core::lease_delegation::{DelegationError, RenewalDelegation};
use std::collections::{BTreeMap, BTreeSet};

fn policy(max_ttl_ms: u64, renewable: bool, exclusive: bool) -> LeasePolicy {
    LeasePolicy {
        max_ttl_ms,
        max_renew_ttl_ms: if renewable { max_ttl_ms } else { 0 },
        renewable,
        exclusive,
    }
}

fn setup_table() -> LeaseTable {
    let mut table = LeaseTable::new();
    table.set_policy(LeaseDomain::WorldSession, policy(10_000, true, true));
    table.set_policy(LeaseDomain::Capability, policy(5_000, true, false));
    table
}

#[test]
fn grant_validation_error_table() {
    let mut table = setup_table();
    let session = table
        .grant(LeaseDomain::WorldSession, "phone", [1; 32], 10_000, 0)
        .unwrap();
    let other_session = table
        .grant(LeaseDomain::WorldSession, "tablet", [2; 32], 10_000, 0)
        .unwrap();

    // Invalid principals and self-delegation.
    assert_eq!(
        RenewalDelegation::grant(
            &mut table,
            "  ",
            "relay",
            BTreeSet::from([session.id]),
            [9; 32],
            5_000,
            0,
        ),
        Err(DelegationError::InvalidPrincipal)
    );
    assert_eq!(
        RenewalDelegation::grant(
            &mut table,
            "phone",
            "",
            BTreeSet::from([session.id]),
            [9; 32],
            5_000,
            0,
        ),
        Err(DelegationError::InvalidPrincipal)
    );
    assert_eq!(
        RenewalDelegation::grant(
            &mut table,
            "phone",
            "phone",
            BTreeSet::from([session.id]),
            [9; 32],
            5_000,
            0,
        ),
        Err(DelegationError::SelfDelegation)
    );

    // Empty lease set.
    assert_eq!(
        RenewalDelegation::grant(
            &mut table,
            "phone",
            "relay",
            BTreeSet::new(),
            [9; 32],
            5_000,
            0
        ),
        Err(DelegationError::Empty)
    );

    // Unknown lease and wrong holder.
    let unknown = LeaseId(999);
    assert_eq!(
        RenewalDelegation::grant(
            &mut table,
            "phone",
            "relay",
            BTreeSet::from([unknown]),
            [9; 32],
            5_000,
            0,
        ),
        Err(DelegationError::Lease(LeaseError::Unknown(unknown)))
    );
    assert_eq!(
        RenewalDelegation::grant(
            &mut table,
            "phone",
            "relay",
            BTreeSet::from([other_session.id]),
            [9; 32],
            5_000,
            0,
        ),
        Err(DelegationError::Lease(LeaseError::WrongHolder(
            other_session.id
        )))
    );

    // Expired lease cannot be delegated.
    assert_eq!(
        RenewalDelegation::grant(
            &mut table,
            "phone",
            "relay",
            BTreeSet::from([session.id]),
            [9; 32],
            5_000,
            10_000,
        ),
        Err(DelegationError::Lease(LeaseError::Expired(session.id)))
    );
}

#[test]
fn delegated_renew_and_renew_all_enforce_delegate_scope_and_lapse() {
    let mut table = setup_table();
    let covered = table
        .grant(LeaseDomain::WorldSession, "phone", [1; 32], 10_000, 0)
        .unwrap();
    let uncovered = table
        .grant(LeaseDomain::WorldSession, "phone", [2; 32], 10_000, 0)
        .unwrap();

    let (delegation, cap) = RenewalDelegation::grant(
        &mut table,
        "phone",
        "relay",
        BTreeSet::from([covered.id]),
        [9; 32],
        60_000,
        0,
    )
    .unwrap();
    assert_eq!(cap.granted_ttl_ms, 5_000);
    assert_eq!(delegation.delegation, cap.id);

    // Wrong presenter is refused.
    assert_eq!(
        delegation.renew(&mut table, "impostor", covered.id, 10_000, 1_000),
        Err(DelegationError::NotDelegate("impostor".to_owned()))
    );

    // Uncovered lease and the delegation's own capability lease are refused.
    assert_eq!(
        delegation.renew(&mut table, "relay", uncovered.id, 10_000, 1_000),
        Err(DelegationError::NotCovered(uncovered.id))
    );
    assert_eq!(
        delegation.renew(&mut table, "relay", delegation.delegation, 5_000, 1_000),
        Err(DelegationError::NotCovered(delegation.delegation))
    );

    // Batched renew_all answers covered and uncovered leases independently.
    let mut batch = BTreeMap::new();
    batch.insert(covered.id, 10_000);
    batch.insert(uncovered.id, 10_000);
    let results = delegation.renew_all(&mut table, "relay", &batch, 2_000);
    assert_eq!(results.len(), 2);
    let renewed = results.get(&covered.id).unwrap().as_ref().unwrap();
    assert_eq!(renewed.holder, "phone");
    assert_eq!(renewed.epoch, covered.epoch);
    assert_eq!(
        results.get(&uncovered.id),
        Some(&Err(DelegationError::NotCovered(uncovered.id)))
    );

    // Once the delegation capability expires at t=5000, renewals fail with DelegationLapsed.
    assert_eq!(
        delegation.renew(&mut table, "relay", covered.id, 10_000, 5_000),
        Err(DelegationError::DelegationLapsed(cap.id))
    );
}
