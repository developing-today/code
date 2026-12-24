//! Graph admission oracle: AdminsAndMembers vs OwnerOnly rules.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::graph::append_list::{AdmissionOutcome, AttributeSubmission, PendingId};
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{AdmissionPolicy, AppendAdmission};

#[test]
fn admins_and_members_vs_owner_only_eligibility() {
    let mut admins = BTreeSet::new();
    admins.insert("alice".to_owned());
    let mut members = BTreeSet::new();
    members.insert("bob".to_owned());

    let both_policy = AdmissionPolicy {
        mode: AppendMode::Open,
        rule: AdmissionRule::AdminsAndMembers,
        members: members.clone(),
        admins: admins.clone(),
        revoked: BTreeSet::new(),
        epoch: 1,
    };

    let mut adm = AppendAdmission::default();
    let admin_sub = AttributeSubmission {
        id: "s-admin".to_owned(),
        idempotency_key: "k-admin".to_owned(),
        bytes: b"a".to_vec(),
        signer: "alice".to_owned(),
        signature_valid: true,
    };
    let member_sub = AttributeSubmission {
        id: "s-member".to_owned(),
        idempotency_key: "k-member".to_owned(),
        bytes: b"m".to_vec(),
        signer: "bob".to_owned(),
        signature_valid: true,
    };
    assert_eq!(
        adm.submit(admin_sub, both_policy.clone())
            .expect("admin ok"),
        AdmissionOutcome::Accepted
    );
    assert_eq!(
        adm.submit(member_sub, both_policy).expect("member ok"),
        AdmissionOutcome::Accepted
    );

    let owner_only = AdmissionPolicy {
        mode: AppendMode::Open,
        rule: AdmissionRule::OwnerOnly,
        members,
        admins,
        revoked: BTreeSet::new(),
        epoch: 2,
    };
    let bob_under_owner = AttributeSubmission {
        id: "s-bob-owner".to_owned(),
        idempotency_key: "k-bob-owner".to_owned(),
        bytes: b"b2".to_vec(),
        signer: "bob".to_owned(),
        signature_valid: true,
    };
    assert_eq!(
        adm.submit(bob_under_owner, owner_only).expect("queued"),
        AdmissionOutcome::Pending(PendingId::from("s-bob-owner"))
    );
}
