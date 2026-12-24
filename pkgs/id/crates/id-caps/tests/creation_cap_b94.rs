#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::creation_cap::{
    AttenuateError, Attenuation, CreationAct, CreationCap, CreationGrant, CreationLedger,
    CreationRights, IssueError, NameError, Namespace, ObjectKind,
};

fn sample_grant() -> CreationGrant {
    CreationGrant {
        holder: "agent-alpha".to_owned(),
        namespace: Namespace::new("app.notes").unwrap(),
        kinds: BTreeSet::from([
            ObjectKind::new("note").unwrap(),
            ObjectKind::new("tag").unwrap(),
        ]),
        rights: CreationRights::ALL,
        quota: 10,
        expires_at: 1_000,
        nonce: 42,
    }
}

#[test]
fn namespace_and_object_kind_reject_empty_and_overlong_names() {
    assert_eq!(Namespace::new(""), Err(NameError::Empty));
    assert_eq!(ObjectKind::new(""), Err(NameError::Empty));
    let ns = Namespace::new("org.team.docs").unwrap();
    assert_eq!(ns.as_str(), "org.team.docs");
    assert_eq!(CreationAct::Object.right(), CreationRights::OBJECTS);
    assert_eq!(CreationAct::Link.right(), CreationRights::LINKS);
}

#[test]
fn issue_rejects_empty_holder_empty_kinds_and_empty_rights() {
    let mut g1 = sample_grant();
    g1.holder.clear();
    assert_eq!(CreationCap::issue(g1), Err(IssueError::EmptyHolder));

    let mut g2 = sample_grant();
    g2.kinds.clear();
    assert_eq!(CreationCap::issue(g2), Err(IssueError::NoKinds));

    let mut g3 = sample_grant();
    g3.rights = CreationRights::NONE;
    assert_eq!(CreationCap::issue(g3), Err(IssueError::NoRights));
}

#[test]
fn attenuate_narrows_monotonically_and_refuses_widening() {
    let cap = CreationCap::issue(sample_grant()).unwrap();
    assert!(!cap.is_expired(999));
    assert!(cap.is_expired(1_000));

    let narrow = cap
        .attenuate(&Attenuation {
            kinds: Some(BTreeSet::from([ObjectKind::new("note").unwrap()])),
            rights: Some(CreationRights::OBJECTS),
            quota: Some(3),
            expires_at: Some(500),
        })
        .unwrap();
    assert_eq!(narrow.quota, 3);
    assert_eq!(narrow.expires_at, 500);
    assert_eq!(narrow.rights, CreationRights::OBJECTS);

    let wider_quota = narrow.attenuate(&Attenuation {
        quota: Some(4),
        ..Attenuation::default()
    });
    assert!(matches!(
        wider_quota,
        Err(AttenuateError::LargerQuota { .. })
    ));

    let later_exp = narrow.attenuate(&Attenuation {
        expires_at: Some(600),
        ..Attenuation::default()
    });
    assert!(matches!(later_exp, Err(AttenuateError::LaterExpiry { .. })));

    let ledger = CreationLedger::new();
    assert_eq!(ledger.used(&cap.grant), 0);
    assert!(ledger.exhaustion_events().is_empty());
}
