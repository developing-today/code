//! Graph admission oracle: approval promotes pending items in approval order.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::graph::append_list::AttributeSubmission;
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{AdmissionPolicy, AppendAdmission};

#[test]
fn approve_promotes_pending_items_in_authoritative_approval_order() {
    let mut members = BTreeSet::new();
    members.insert("bob".to_owned());
    let policy = AdmissionPolicy {
        mode: AppendMode::Moderated,
        rule: AdmissionRule::Members,
        members,
        admins: BTreeSet::new(),
        revoked: BTreeSet::new(),
        epoch: 1,
    };

    let mut adm = AppendAdmission::default();
    for (id, key) in [("sub-first", "k1"), ("sub-second", "k2")] {
        let sub = AttributeSubmission {
            id: id.to_owned(),
            idempotency_key: key.to_owned(),
            bytes: id.as_bytes().to_vec(),
            signer: "bob".to_owned(),
            signature_valid: true,
        };
        adm.submit(sub, policy.clone()).expect("queue pending");
    }

    adm.approve("sub-second", &policy).expect("approve second");
    adm.approve("sub-first", &policy).expect("approve first");

    assert!(adm.pending().is_empty());
    assert_eq!(
        adm.accepted(),
        &["sub-second".to_owned(), "sub-first".to_owned()]
    );
}
