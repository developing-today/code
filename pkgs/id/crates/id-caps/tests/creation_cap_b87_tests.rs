#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::creation_cap::{
    Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant, CreationLedger,
    CreationRequest, CreationRights, MAX_KIND_LEN, MAX_NAMESPACE_LEN, Namespace, ObjectKind,
    SourceEvent,
};

#[test]
fn namespace_and_object_kind_validate_length_and_emptiness() {
    assert!(Namespace::new("").is_err());
    assert!(ObjectKind::new("").is_err());
    assert!(Namespace::new(&"a".repeat(MAX_NAMESPACE_LEN + 1)).is_err());
    assert!(ObjectKind::new(&"k".repeat(MAX_KIND_LEN + 1)).is_err());

    let ns = Namespace::new("org.example.world").unwrap();
    let kind = ObjectKind::new("note").unwrap();
    assert_eq!(ns.as_str(), "org.example.world");
    assert_eq!(kind.as_str(), "note");
}

#[test]
fn creation_rights_bitflags_roundtrip_and_contain() {
    assert_eq!(CreationRights::NONE.bits(), 0);
    assert_eq!(
        CreationRights::OBJECTS.union(CreationRights::LINKS),
        CreationRights::ALL
    );
    assert!(CreationRights::ALL.contains(CreationRights::OBJECTS));
    assert!(CreationRights::ALL.contains(CreationRights::LINKS));
    assert!(!CreationRights::OBJECTS.contains(CreationRights::LINKS));
    assert_eq!(CreationRights::from_bits(0b11), Some(CreationRights::ALL));
    assert_eq!(CreationRights::from_bits(0b100), None);
}

#[test]
fn creation_cap_issue_expiry_and_attenuation() {
    let note = ObjectKind::new("note").unwrap();
    let card = ObjectKind::new("card").unwrap();
    let grant = CreationGrant {
        holder: "agent-1".to_string(),
        namespace: Namespace::new("world.demo").unwrap(),
        kinds: BTreeSet::from([note.clone(), card]),
        rights: CreationRights::ALL,
        quota: 100,
        expires_at: 2_000,
        nonce: 7,
    };

    let cap = CreationCap::issue(grant).unwrap();
    assert!(!cap.is_expired(1_999));
    assert!(cap.is_expired(2_000));

    let narrowed = cap
        .attenuate(&Attenuation {
            kinds: Some(BTreeSet::from([note])),
            rights: Some(CreationRights::OBJECTS),
            quota: Some(25),
            expires_at: Some(1_500),
        })
        .unwrap();
    assert_eq!(narrowed.kinds.len(), 1);
    assert_eq!(narrowed.rights, CreationRights::OBJECTS);
    assert_eq!(narrowed.quota, 25);
    assert!(narrowed.is_expired(1_500));

    // Widening quota or expiry is refused.
    assert!(
        cap.attenuate(&Attenuation {
            kinds: None,
            rights: None,
            quota: Some(101),
            expires_at: None,
        })
        .is_err()
    );
}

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
