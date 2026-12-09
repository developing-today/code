#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::creation_cap::{
    Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant, CreationLedger,
    CreationRequest, CreationRights, IssueError, NameError, Namespace, ObjectKind, SourceEvent,
};

fn sample_grant(quota: u64, expires_at: u64) -> CreationGrant {
    CreationGrant {
        holder: "agent-alpha".to_owned(),
        namespace: Namespace::new("notes/shared").unwrap(),
        kinds: BTreeSet::from([ObjectKind::new("note").unwrap()]),
        rights: CreationRights::ALL,
        quota,
        expires_at,
        nonce: 7,
    }
}

#[test]
fn namespace_and_object_kind_reject_empty_and_bad_segments() {
    assert_eq!(Namespace::new("").unwrap_err(), NameError::Empty);
    assert_eq!(Namespace::new("a//b").unwrap_err(), NameError::EmptySegment);
    assert_eq!(ObjectKind::new("").unwrap_err(), NameError::Empty);
    assert_eq!(Namespace::new("notes/shared").unwrap().as_str(), "notes/shared");
}

#[test]
fn issue_and_attenuate_enforce_strict_narrowing() {
    let mut bad = sample_grant(5, 1_000);
    bad.rights = CreationRights::NONE;
    assert_eq!(CreationCap::issue(bad).unwrap_err(), IssueError::NoRights);

    let cap = CreationCap::issue(sample_grant(5, 1_000)).unwrap();
    let narrower = cap
        .attenuate(&Attenuation {
            kinds: None,
            rights: Some(CreationRights::OBJECTS),
            quota: Some(2),
            expires_at: Some(800),
        })
        .unwrap();
    assert_eq!(narrower.quota, 2);
    assert_eq!(narrower.expires_at, 800);
    assert!(narrower
        .attenuate(&Attenuation {
            quota: Some(3),
            ..Attenuation::default()
        })
        .is_err());
}

#[test]
fn ledger_authorizes_within_quota_and_records_exhaustion() {
    let cap = CreationCap::issue(sample_grant(1, 1_000)).unwrap();
    let mut ledger = CreationLedger::new();
    let req = CreationRequest {
        namespace: Namespace::new("notes/shared").unwrap(),
        kind: ObjectKind::new("note").unwrap(),
        act: CreationAct::Object,
        source: SourceEvent::Fetch {
            url: "https://example.org/doc".to_owned(),
            capture: [9u8; 32],
        },
    };
    let prov = ledger.authorize(&cap, &req, 500).unwrap();
    assert_eq!(prov.sequence, 1);
    assert_eq!(ledger.used(&cap.grant), 1);

    let err = ledger.authorize(&cap, &req, 501).unwrap_err();
    assert!(matches!(err, CreationDenial::QuotaExhausted { .. }));
    assert_eq!(ledger.exhaustion_events().len(), 1);
}
