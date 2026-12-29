//! Defensive offline-replay adversarial tests for `id_core::lease_delegation`
//! (`Refs #21470`).
//!
//! Verifies fail-closed delegation granting, narrow renew-only authority, expiry/cancellation
//! boundaries, and batch renewal isolation:
//! - blank/whitespace principals, self-delegation, empty lease sets, unknown/expired leases,
//!   wrong-holder leases, and non-renewable leases are all rejected at `grant()`
//! - a delegate cannot renew uncovered leases or self-renew its own `Capability` lease
//! - expiry at the exact `now_ms == expires_at` boundary and cancellation halt renewals
//! - `renew_all` isolates per-lease outcomes while preserving holder, epoch, and TTL ceilings
//! - non-delegate presenters fail closed even while the delegation is live

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_core::lease::{LeaseDomain, LeaseError, LeaseId, LeasePolicy, LeaseTable, WireLease};
use id_core::lease_delegation::{DelegationError, RenewalDelegation};

const HOLDER: &str = "device-holder";
const RELAY: &str = "member-relay";

fn policy(max_ttl_ms: u64, max_renew_ttl_ms: u64, renewable: bool) -> LeasePolicy {
    LeasePolicy {
        max_ttl_ms,
        max_renew_ttl_ms,
        renewable,
        exclusive: false,
    }
}

fn setup_table() -> LeaseTable {
    let mut table = LeaseTable::new();
    table.set_policy(LeaseDomain::WorldSession, policy(10_000, 8_000, true));
    table.set_policy(LeaseDomain::Capability, policy(5_000, 5_000, true));
    table.set_policy(LeaseDomain::GrantHold, policy(10_000, 0, false));
    table
}

fn grant_session(table: &mut LeaseTable, holder: &str, scope_byte: u8, now_ms: u64) -> WireLease {
    table
        .grant(
            LeaseDomain::WorldSession,
            holder,
            [scope_byte; 32],
            10_000,
            now_ms,
        )
        .unwrap()
}

#[test]
fn grant_rejects_invalid_principals_self_delegation_empty_wrong_holder_and_nonrenewable() {
    let mut table = setup_table();
    let session = grant_session(&mut table, HOLDER, 1, 0);
    let other_holder_session = grant_session(&mut table, "other-holder", 2, 0);
    let non_renewable = table
        .grant(LeaseDomain::GrantHold, HOLDER, [3; 32], 10_000, 0)
        .unwrap();

    // Blank / whitespace holder or delegate
    for (h, d) in [("", RELAY), ("   ", RELAY), (HOLDER, ""), (HOLDER, "\t\n")] {
        assert_eq!(
            RenewalDelegation::grant(
                &mut table,
                h,
                d,
                BTreeSet::from([session.id]),
                [9; 32],
                5_000,
                0,
            ),
            Err(DelegationError::InvalidPrincipal)
        );
    }

    // Self-delegation is rejected
    assert_eq!(
        RenewalDelegation::grant(
            &mut table,
            HOLDER,
            HOLDER,
            BTreeSet::from([session.id]),
            [9; 32],
            5_000,
            0,
        ),
        Err(DelegationError::SelfDelegation)
    );

    // Empty lease set is rejected
    assert_eq!(
        RenewalDelegation::grant(
            &mut table,
            HOLDER,
            RELAY,
            BTreeSet::new(),
            [9; 32],
            5_000,
            0
        ),
        Err(DelegationError::Empty)
    );

    // Lease owned by another holder is rejected with WrongHolder
    assert_eq!(
        RenewalDelegation::grant(
            &mut table,
            HOLDER,
            RELAY,
            BTreeSet::from([other_holder_session.id]),
            [9; 32],
            5_000,
            0,
        ),
        Err(DelegationError::Lease(LeaseError::WrongHolder(
            other_holder_session.id
        )))
    );

    // Non-renewable lease is rejected with NotRenewable
    assert_eq!(
        RenewalDelegation::grant(
            &mut table,
            HOLDER,
            RELAY,
            BTreeSet::from([non_renewable.id]),
            [9; 32],
            5_000,
            0,
        ),
        Err(DelegationError::Lease(LeaseError::NotRenewable(
            non_renewable.id
        )))
    );

    // Unknown lease ID is rejected with Unknown
    let unknown_id = LeaseId(0xEEEE);
    assert_eq!(
        RenewalDelegation::grant(
            &mut table,
            HOLDER,
            RELAY,
            BTreeSet::from([unknown_id]),
            [9; 32],
            5_000,
            0,
        ),
        Err(DelegationError::Lease(LeaseError::Unknown(unknown_id)))
    );

    // Expired lease (past its 10_000 ms TTL) is rejected with Expired
    assert_eq!(
        RenewalDelegation::grant(
            &mut table,
            HOLDER,
            RELAY,
            BTreeSet::from([session.id]),
            [9; 32],
            5_000,
            10_000,
        ),
        Err(DelegationError::Lease(LeaseError::Expired(session.id)))
    );
}

#[test]
fn delegate_cannot_renew_uncovered_leases_or_its_own_delegation_capability() {
    let mut table = setup_table();
    let covered = grant_session(&mut table, HOLDER, 1, 0);
    let uncovered = grant_session(&mut table, HOLDER, 2, 0);

    let (delegation, cap) = RenewalDelegation::grant(
        &mut table,
        HOLDER,
        RELAY,
        BTreeSet::from([covered.id]),
        [9; 32],
        5_000,
        0,
    )
    .unwrap();

    // Uncovered lease held by the same holder is refused.
    assert_eq!(
        delegation.renew(&mut table, RELAY, uncovered.id, 4_000, 1_000),
        Err(DelegationError::NotCovered(uncovered.id))
    );

    // Relay cannot self-extend its own delegation capability through RenewalDelegation::renew.
    assert_eq!(
        delegation.renew(&mut table, RELAY, cap.id, 5_000, 1_000),
        Err(DelegationError::NotCovered(cap.id))
    );

    // Even if a forged struct inserted cap.id into leases, id == self.delegation is still refused.
    let mut tampered = delegation.clone();
    tampered.leases.insert(cap.id);
    assert_eq!(
        tampered.renew(&mut table, RELAY, cap.id, 5_000, 1_000),
        Err(DelegationError::NotCovered(cap.id))
    );
}

#[test]
fn delegation_lapse_at_exact_expiry_boundary_and_cancellation_halt_renewals() {
    let mut table = setup_table();
    let session = grant_session(&mut table, HOLDER, 1, 0);
    let (delegation, _cap) = RenewalDelegation::grant(
        &mut table,
        HOLDER,
        RELAY,
        BTreeSet::from([session.id]),
        [9; 32],
        60_000, // capped to Capability policy max_ttl_ms = 5_000
        0,
    )
    .unwrap();

    // At 4_999 ms (1 ms before expiry), renewal succeeds.
    assert!(
        delegation
            .renew(&mut table, RELAY, session.id, 4_000, 4_999)
            .is_ok()
    );

    // At exact expiry boundary 5_000 ms, delegation is lapsed.
    assert_eq!(
        delegation.renew(&mut table, RELAY, session.id, 4_000, 5_000),
        Err(DelegationError::DelegationLapsed(delegation.delegation))
    );

    // Fresh delegation cancelled by the relay/holder immediately stops working before expiry.
    let (delegation2, cap2) = RenewalDelegation::grant(
        &mut table,
        HOLDER,
        RELAY,
        BTreeSet::from([session.id]),
        [10; 32],
        5_000,
        1_000,
    )
    .unwrap();
    let _ = table.cancel(cap2.id, RELAY);
    assert_eq!(
        delegation2.renew(&mut table, RELAY, session.id, 4_000, 2_000),
        Err(DelegationError::DelegationLapsed(cap2.id))
    );
}

#[test]
fn renew_all_isolates_per_lease_outcomes_and_preserves_holder_epoch_and_ttl_ceiling() {
    let mut table = setup_table();
    let s1 = grant_session(&mut table, HOLDER, 1, 0);
    let s2 = grant_session(&mut table, HOLDER, 2, 0);
    let uncovered = grant_session(&mut table, HOLDER, 3, 0);

    let (delegation, cap) = RenewalDelegation::grant(
        &mut table,
        HOLDER,
        RELAY,
        BTreeSet::from([s1.id, s2.id]),
        [11; 32],
        5_000,
        0,
    )
    .unwrap();

    let mut batch = BTreeMap::new();
    batch.insert(s1.id, 99_999); // exceeds max_renew_ttl_ms (8_000), must clamp
    batch.insert(uncovered.id, 4_000);
    batch.insert(cap.id, 4_000);

    let outcomes = delegation.renew_all(&mut table, RELAY, &batch, 2_000);
    assert_eq!(outcomes.len(), 3);

    let renewed_s1 = outcomes.get(&s1.id).unwrap().as_ref().unwrap();
    assert_eq!(renewed_s1.holder, HOLDER);
    assert_eq!(renewed_s1.epoch, s1.epoch);
    assert_eq!(renewed_s1.granted_ttl_ms, 8_000);

    assert_eq!(
        outcomes.get(&uncovered.id).unwrap(),
        &Err(DelegationError::NotCovered(uncovered.id))
    );
    assert_eq!(
        outcomes.get(&cap.id).unwrap(),
        &Err(DelegationError::NotCovered(cap.id))
    );
}

#[test]
fn non_delegate_and_holder_impersonation_fail_closed() {
    let mut table = setup_table();
    let session = grant_session(&mut table, HOLDER, 1, 0);
    let (delegation, _) = RenewalDelegation::grant(
        &mut table,
        HOLDER,
        RELAY,
        BTreeSet::from([session.id]),
        [12; 32],
        5_000,
        0,
    )
    .unwrap();

    // Neither an unrelated presenter nor the holder itself may present through the relay's delegation.
    for presenter in ["outsider", HOLDER, ""] {
        assert_eq!(
            delegation.renew(&mut table, presenter, session.id, 4_000, 1_000),
            Err(DelegationError::NotDelegate(presenter.to_owned()))
        );
    }
}
