#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::creation_cap::{
    Attenuation, CreationCap, CreationGrant, CreationRights, MAX_KIND_LEN, MAX_NAMESPACE_LEN,
    Namespace, ObjectKind,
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
