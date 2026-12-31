//! Defensive offline-replay verification suite for `id_caps::creation_cap` (Refs #18845).
//!
//! Validates curator creation capability invariants under offline replay:
//! issuance refusal on empty holder/kinds/rights and nonce-separated `GrantId`
//! determinism, monotonic attenuation refusing any widening, shared grant quota
//! accounting across parent and attenuated copies with single first-exhaustion
//! journaling, fixed authorization check precedence, travelling `Provenance`
//! digest tamper sensitivity, and strict serde validation of `Namespace`,
//! `ObjectKind`, and `CreationRights`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::creation_cap::{
    AttenuateError, Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant,
    CreationLedger, CreationRequest, CreationRights, IssueError, MAX_KIND_LEN, MAX_NAMESPACE_LEN,
    NameError, Namespace, ObjectKind, SourceEvent,
};

fn ns(name: &str) -> Namespace {
    Namespace::new(name).unwrap()
}

fn kind(name: &str) -> ObjectKind {
    ObjectKind::new(name).unwrap()
}

fn kinds(names: &[&str]) -> BTreeSet<ObjectKind> {
    names.iter().map(|n| kind(n)).collect()
}

fn sample_grant(nonce: u64) -> CreationGrant {
    CreationGrant {
        holder: "curator.viewer".to_owned(),
        namespace: ns("world/library"),
        kinds: kinds(&["note", "bookmark"]),
        rights: CreationRights::ALL,
        quota: 3,
        expires_at: 2_000,
        nonce,
    }
}

fn fetch_source(tag: u8) -> SourceEvent {
    SourceEvent::Fetch {
        url: format!("https://example.invalid/item/{tag}"),
        capture: [tag; 32],
    }
}

#[test]
fn issuance_validation_and_nonce_isolated_grant_id_determinism() {
    let mut bad_holder = sample_grant(1);
    bad_holder.holder.clear();
    assert_eq!(CreationCap::issue(bad_holder), Err(IssueError::EmptyHolder));

    let mut bad_kinds = sample_grant(1);
    bad_kinds.kinds.clear();
    assert_eq!(CreationCap::issue(bad_kinds), Err(IssueError::NoKinds));

    let mut bad_rights = sample_grant(1);
    bad_rights.rights = CreationRights::NONE;
    assert_eq!(CreationCap::issue(bad_rights), Err(IssueError::NoRights));

    let cap_a1 = CreationCap::issue(sample_grant(42)).unwrap();
    let cap_a2 = CreationCap::issue(sample_grant(42)).unwrap();
    let cap_b = CreationCap::issue(sample_grant(43)).unwrap();
    assert_eq!(cap_a1.grant, cap_a2.grant);
    assert_ne!(cap_a1.grant, cap_b.grant);
}

#[test]
fn monotonic_attenuation_refuses_widening_and_empty_capabilities() {
    let base = CreationCap::issue(CreationGrant {
        holder: "curator.bridge".to_owned(),
        namespace: ns("world/chat"),
        kinds: kinds(&["message"]),
        rights: CreationRights::OBJECTS,
        quota: 5,
        expires_at: 1_000,
        nonce: 7,
    })
    .unwrap();

    assert_eq!(
        base.attenuate(&Attenuation {
            kinds: Some(BTreeSet::new()),
            ..Attenuation::default()
        }),
        Err(AttenuateError::NoKinds)
    );
    assert_eq!(
        base.attenuate(&Attenuation {
            kinds: Some(kinds(&["message", "admin-event"])),
            ..Attenuation::default()
        }),
        Err(AttenuateError::KindNotHeld(kind("admin-event")))
    );
    assert_eq!(
        base.attenuate(&Attenuation {
            rights: Some(CreationRights::NONE),
            ..Attenuation::default()
        }),
        Err(AttenuateError::NoRights)
    );
    assert_eq!(
        base.attenuate(&Attenuation {
            rights: Some(CreationRights::ALL),
            ..Attenuation::default()
        }),
        Err(AttenuateError::RightsNotHeld {
            held: CreationRights::OBJECTS,
            requested: CreationRights::ALL,
        })
    );
    assert_eq!(
        base.attenuate(&Attenuation {
            quota: Some(6),
            ..Attenuation::default()
        }),
        Err(AttenuateError::LargerQuota {
            held: 5,
            requested: 6,
        })
    );
    assert_eq!(
        base.attenuate(&Attenuation {
            expires_at: Some(1_001),
            ..Attenuation::default()
        }),
        Err(AttenuateError::LaterExpiry {
            held: 1_000,
            requested: 1_001,
        })
    );

    let narrowed = base
        .attenuate(&Attenuation {
            quota: Some(2),
            expires_at: Some(900),
            ..Attenuation::default()
        })
        .unwrap();
    assert_eq!(narrowed.grant, base.grant);
    assert_eq!(narrowed.holder, base.holder);
    assert_eq!(narrowed.namespace, base.namespace);
    assert_eq!(narrowed.quota, 2);
    assert_eq!(narrowed.expires_at, 900);
}

#[test]
fn shared_grant_quota_across_attenuated_copies_and_single_exhaustion_event() {
    let parent = CreationCap::issue(sample_grant(10)).unwrap();
    let child = parent
        .attenuate(&Attenuation {
            kinds: Some(kinds(&["note"])),
            rights: Some(CreationRights::OBJECTS),
            quota: Some(2),
            expires_at: Some(1_500),
        })
        .unwrap();

    let mut ledger = CreationLedger::new();
    let req = CreationRequest {
        namespace: ns("world/library"),
        kind: kind("note"),
        act: CreationAct::Object,
        source: fetch_source(1),
    };

    let p1 = ledger.authorize(&parent, &req, 100).unwrap();
    let p2 = ledger.authorize(&child, &req, 101).unwrap();
    assert_eq!(p1.sequence, 1);
    assert_eq!(p2.sequence, 2);
    assert_eq!(ledger.used(&parent.grant), 2);

    // Child cap (quota=2) is now exhausted even though parent has quota=3.
    let denied_child = ledger.authorize(&child, &req, 102).unwrap_err();
    match denied_child {
        CreationDenial::QuotaExhausted(ref ev) => {
            assert_eq!(ev.grant, parent.grant);
            assert_eq!(ev.quota, 2);
            assert_eq!(ev.used, 2);
            assert_eq!(ev.at, 102);
        }
        other => panic!("expected QuotaExhausted, got {other:?}"),
    }
    assert_eq!(ledger.exhaustion_events().len(), 1);
    assert_eq!(ledger.used(&parent.grant), 2);

    // Parent can still consume its 3rd creation, then hits exhaustion without
    // duplicating the per-grant exhaustion journal entry.
    let p3 = ledger.authorize(&parent, &req, 103).unwrap();
    assert_eq!(p3.sequence, 3);
    let denied_parent = ledger.authorize(&parent, &req, 104).unwrap_err();
    assert!(matches!(denied_parent, CreationDenial::QuotaExhausted(_)));
    assert_eq!(ledger.exhaustion_events().len(), 1);
    assert_eq!(ledger.exhaustion_events()[0].at, 102);
}

#[test]
fn authorization_check_precedence_short_circuits_without_spending_quota() {
    let cap = CreationCap::issue(CreationGrant {
        holder: "curator.strict".to_owned(),
        namespace: ns("world/allowed"),
        kinds: kinds(&["note"]),
        rights: CreationRights::OBJECTS,
        quota: 0,
        expires_at: 500,
        nonce: 99,
    })
    .unwrap();

    let mut ledger = CreationLedger::new();
    let bad_all = CreationRequest {
        namespace: ns("world/other"),
        kind: kind("forbidden"),
        act: CreationAct::Link,
        source: fetch_source(9),
    };

    // 1. Expiry (now == expires_at) beats every other error.
    assert_eq!(
        ledger.authorize(&cap, &bad_all, 500),
        Err(CreationDenial::Expired {
            expires_at: 500,
            now: 500,
        })
    );
    // 2. WrongNamespace beats KindNotGranted, ActNotGranted, QuotaExhausted.
    assert_eq!(
        ledger.authorize(&cap, &bad_all, 499),
        Err(CreationDenial::WrongNamespace {
            held: ns("world/allowed"),
            requested: ns("world/other"),
        })
    );
    // 3. KindNotGranted beats ActNotGranted and QuotaExhausted.
    let bad_kind = CreationRequest {
        namespace: ns("world/allowed"),
        ..bad_all.clone()
    };
    assert_eq!(
        ledger.authorize(&cap, &bad_kind, 499),
        Err(CreationDenial::KindNotGranted(kind("forbidden")))
    );
    // 4. ActNotGranted beats QuotaExhausted.
    let bad_act = CreationRequest {
        kind: kind("note"),
        ..bad_kind
    };
    assert_eq!(
        ledger.authorize(&cap, &bad_act, 499),
        Err(CreationDenial::ActNotGranted(CreationAct::Link))
    );
    // None of the earlier refusals recorded an exhaustion event or spent quota.
    assert!(ledger.exhaustion_events().is_empty());
    assert_eq!(ledger.used(&cap.grant), 0);

    // 5. Valid act finally reaches QuotaExhausted (quota == 0).
    let valid_req = CreationRequest {
        act: CreationAct::Object,
        ..bad_act
    };
    assert!(matches!(
        ledger.authorize(&cap, &valid_req, 499),
        Err(CreationDenial::QuotaExhausted(_))
    ));
    assert_eq!(ledger.exhaustion_events().len(), 1);
}

#[test]
fn travelling_provenance_sequence_and_digest_tamper_sensitivity() {
    let cap = CreationCap::issue(sample_grant(55)).unwrap();
    let mut ledger = CreationLedger::new();
    let req = CreationRequest {
        namespace: ns("world/library"),
        kind: kind("bookmark"),
        act: CreationAct::Link,
        source: SourceEvent::Bridge {
            network: "irc.libera".to_owned(),
            message_id: "msg-0088".to_owned(),
        },
    };

    let p1 = ledger.authorize(&cap, &req, 1_000).unwrap();
    let p2 = ledger.authorize(&cap, &req, 1_000).unwrap();
    assert_eq!(p1.sequence, 1);
    assert_eq!(p2.sequence, 2);
    assert_ne!(p1.digest(), p2.digest());

    // Serde roundtrip preserves exact canonical digest.
    let json = serde_json::to_string(&p1).unwrap();
    let roundtripped: id_caps::creation_cap::Provenance = serde_json::from_str(&json).unwrap();
    assert_eq!(roundtripped, p1);
    assert_eq!(roundtripped.digest(), p1.digest());

    // Mutating created_at or holder alters the travelling digest.
    let mut tampered = p1.clone();
    tampered.created_at += 1;
    assert_ne!(tampered.digest(), p1.digest());
}

#[test]
fn namespace_object_kind_and_rights_validation_enforced_across_serde() {
    assert_eq!(Namespace::new(""), Err(NameError::Empty));
    assert_eq!(
        Namespace::new(&"a".repeat(MAX_NAMESPACE_LEN + 1)),
        Err(NameError::TooLong {
            len: MAX_NAMESPACE_LEN + 1,
            max: MAX_NAMESPACE_LEN,
        })
    );
    assert_eq!(
        Namespace::new("world//nested"),
        Err(NameError::EmptySegment)
    );
    assert_eq!(Namespace::new("/leading"), Err(NameError::EmptySegment));
    assert_eq!(Namespace::new("bad space"), Err(NameError::BadChar(' ')));

    assert_eq!(ObjectKind::new(""), Err(NameError::Empty));
    assert_eq!(
        ObjectKind::new(&"k".repeat(MAX_KIND_LEN + 1)),
        Err(NameError::TooLong {
            len: MAX_KIND_LEN + 1,
            max: MAX_KIND_LEN,
        })
    );
    assert_eq!(ObjectKind::new("Upper"), Err(NameError::BadChar('U')));

    // Deserializing invalid names fails closed via serde(try_from = "String").
    assert!(serde_json::from_str::<Namespace>("\"world//bad\"").is_err());
    assert!(serde_json::from_str::<ObjectKind>("\"BadKind\"").is_err());

    // Unknown rights bits are refused.
    assert_eq!(CreationRights::from_bits(0b00), Some(CreationRights::NONE));
    assert_eq!(CreationRights::from_bits(0b11), Some(CreationRights::ALL));
    assert_eq!(CreationRights::from_bits(0b100), None);
    assert_eq!(
        CreationRights::OBJECTS.union(CreationRights::LINKS),
        CreationRights::ALL
    );
}
