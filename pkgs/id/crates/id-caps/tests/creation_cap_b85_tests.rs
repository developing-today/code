#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::creation_cap::{
    AttenuateError, Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant,
    CreationLedger, CreationRequest, CreationRights, IssueError, NameError, Namespace, ObjectKind,
    SourceEvent,
};

fn sample_cap(quota: u64) -> CreationCap {
    let grant = CreationGrant {
        holder: "agent-alpha".to_owned(),
        namespace: Namespace::new("app.notes").unwrap(),
        kinds: BTreeSet::from([ObjectKind::new("note").unwrap()]),
        rights: CreationRights::ALL,
        quota,
        expires_at: 1_000,
        nonce: 7,
    };
    CreationCap::issue(grant).expect("valid grant")
}

#[test]
fn namespace_and_object_kind_reject_empty_and_bad_names() {
    assert_eq!(Namespace::new(""), Err(NameError::Empty));
    assert_eq!(ObjectKind::new(""), Err(NameError::Empty));
    assert!(Namespace::new("org.team.docs").is_ok());
    assert!(ObjectKind::new("task").is_ok());

    let bad_grant = CreationGrant {
        holder: String::new(),
        namespace: Namespace::new("app.notes").unwrap(),
        kinds: BTreeSet::from([ObjectKind::new("note").unwrap()]),
        rights: CreationRights::OBJECTS,
        quota: 10,
        expires_at: 500,
        nonce: 1,
    };
    assert_eq!(CreationCap::issue(bad_grant), Err(IssueError::EmptyHolder));
}

#[test]
fn attenuation_cannot_widen_quota_or_expiry() {
    let cap = sample_cap(10);
    let wider_quota = Attenuation {
        quota: Some(11),
        ..Attenuation::default()
    };
    assert_eq!(
        cap.attenuate(&wider_quota),
        Err(AttenuateError::LargerQuota {
            held: 10,
            requested: 11,
        })
    );

    let narrower = Attenuation {
        quota: Some(5),
        expires_at: Some(500),
        rights: Some(CreationRights::OBJECTS),
        ..Attenuation::default()
    };
    let sub = cap.attenuate(&narrower).expect("valid narrowing");
    assert_eq!(sub.quota, 5);
    assert_eq!(sub.expires_at, 500);
    assert_eq!(sub.rights, CreationRights::OBJECTS);
}

#[test]
fn ledger_authorizes_up_to_quota_and_records_exhaustion() {
    let cap = sample_cap(1);
    let mut ledger = CreationLedger::new();
    let req = CreationRequest {
        namespace: Namespace::new("app.notes").unwrap(),
        kind: ObjectKind::new("note").unwrap(),
        act: CreationAct::Object,
        source: SourceEvent::Bridge {
            network: "irc".to_owned(),
            message_id: "m1".to_owned(),
        },
    };
    let prov = ledger.authorize(&cap, &req, 100).expect("first call fits quota");
    assert_eq!(prov.sequence, 1);
    assert_eq!(ledger.used(&cap.grant), 1);

    let denied = ledger.authorize(&cap, &req, 101).unwrap_err();
    assert!(matches!(denied, CreationDenial::QuotaExhausted(_)));
    assert_eq!(ledger.exhaustion_events().len(), 1);
}
