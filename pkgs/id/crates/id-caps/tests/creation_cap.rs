//! Oracle for #18845 slice 1 (IDEA-0487): creation capabilities for
//! curator apps. Scope is one namespace and a set of kinds and can only
//! narrow; provenance names the source event; quota is counted per grant
//! and its exhaustion is a recorded event, not a silent drop.
//!
//! ABI.md drift-audit note (Run 135, 2026-12-27T20:22:22Z, Refs #20792, Refs #20785).
//! Audited against pkgs/id/examples/roc-world/ABI.md, pkgs/id/examples/roc-web-wasm/ABI.md,
//! and Roc platform bindings (roc-world, roc-web-wasm, roc-stdio).
//! Scope: pure safe Rust creation-capability oracle test (CreationCap, CreationLedger);
//! zero unsafe, zero FFI exports, zero Roc host ABI shims, and zero drift at de2fe9d0.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::creation_cap::{
    AttenuateError, Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant,
    CreationLedger, CreationRequest, CreationRights, IssueError, MAX_KIND_LEN, MAX_NAMESPACE_LEN,
    NameError, Namespace, ObjectKind, SourceEvent,
};

const NOW: u64 = 1_000;
const EXPIRES: u64 = 2_000;

fn ns(name: &str) -> Namespace {
    Namespace::new(name).unwrap()
}

fn kind(name: &str) -> ObjectKind {
    ObjectKind::new(name).unwrap()
}

fn kinds(names: &[&str]) -> BTreeSet<ObjectKind> {
    names.iter().map(|name| kind(name)).collect()
}

fn grant(quota: u64, nonce: u64) -> CreationGrant {
    CreationGrant {
        holder: "gemini-viewer".to_owned(),
        namespace: ns("gemini/captures"),
        kinds: kinds(&["capsule", "reply"]),
        rights: CreationRights::ALL,
        quota,
        expires_at: EXPIRES,
        nonce,
    }
}

fn cap(quota: u64) -> CreationCap {
    CreationCap::issue(grant(quota, 7)).unwrap()
}

fn fetch() -> SourceEvent {
    SourceEvent::Fetch {
        url: "gemini://example.org/".to_owned(),
        capture: [9; 32],
    }
}

fn request(namespace: &str, kind_name: &str, act: CreationAct) -> CreationRequest {
    CreationRequest {
        namespace: ns(namespace),
        kind: kind(kind_name),
        act,
        source: fetch(),
    }
}

#[test]
fn issue_refuses_empty_holder_kinds_or_rights() {
    let mut no_holder = grant(5, 1);
    no_holder.holder.clear();
    assert_eq!(CreationCap::issue(no_holder), Err(IssueError::EmptyHolder));

    let mut no_kinds = grant(5, 1);
    no_kinds.kinds.clear();
    assert_eq!(CreationCap::issue(no_kinds), Err(IssueError::NoKinds));

    let mut no_rights = grant(5, 1);
    no_rights.rights = CreationRights::NONE;
    assert_eq!(CreationCap::issue(no_rights), Err(IssueError::NoRights));
}

#[test]
fn grant_id_is_deterministic_and_nonce_separates_grants() {
    let a = CreationCap::issue(grant(5, 1)).unwrap();
    let b = CreationCap::issue(grant(5, 1)).unwrap();
    let c = CreationCap::issue(grant(5, 2)).unwrap();
    assert_eq!(a.grant, b.grant);
    assert_ne!(a.grant, c.grant);
    assert_eq!(a.grant.to_string().len(), 64);
}

#[test]
fn scope_matrix_allows_only_the_granted_namespace_kind_and_act() {
    let objects_only = cap(100)
        .attenuate(&Attenuation {
            rights: Some(CreationRights::OBJECTS),
            ..Attenuation::default()
        })
        .unwrap();
    let mut ledger = CreationLedger::new();

    let ok = ledger.authorize(
        &objects_only,
        &request("gemini/captures", "capsule", CreationAct::Object),
        NOW,
    );
    assert!(ok.is_ok());

    let wrong_ns = ledger.authorize(
        &objects_only,
        &request("gemini/other", "capsule", CreationAct::Object),
        NOW,
    );
    assert!(matches!(
        wrong_ns,
        Err(CreationDenial::WrongNamespace { .. })
    ));

    let wrong_kind = ledger.authorize(
        &objects_only,
        &request("gemini/captures", "page", CreationAct::Object),
        NOW,
    );
    assert_eq!(
        wrong_kind,
        Err(CreationDenial::KindNotGranted(kind("page")))
    );

    let wrong_act = ledger.authorize(
        &objects_only,
        &request("gemini/captures", "capsule", CreationAct::Link),
        NOW,
    );
    assert_eq!(
        wrong_act,
        Err(CreationDenial::ActNotGranted(CreationAct::Link))
    );

    // Refusals change no count.
    assert_eq!(ledger.used(&objects_only.grant), 1);
}

#[test]
fn provenance_carries_the_source_event_and_a_stable_digest() {
    let held = cap(10);
    let mut ledger = CreationLedger::new();
    let bridged = CreationRequest {
        source: SourceEvent::Bridge {
            network: "libera".to_owned(),
            message_id: "m-42".to_owned(),
        },
        ..request("gemini/captures", "reply", CreationAct::Link)
    };
    let first = ledger
        .authorize(
            &held,
            &request("gemini/captures", "capsule", CreationAct::Object),
            NOW,
        )
        .unwrap();
    let second = ledger.authorize(&held, &bridged, NOW + 1).unwrap();

    assert_eq!(first.grant, held.grant);
    assert_eq!(first.holder, "gemini-viewer");
    assert_eq!(first.source, fetch());
    assert_eq!(first.sequence, 1);
    assert_eq!(first.created_at, NOW);
    assert_eq!(second.sequence, 2);
    assert_eq!(second.act, CreationAct::Link);
    assert_eq!(second.source, bridged.source);

    assert_eq!(ledger.used(&held.grant), 2);
    let reread: id_caps::creation_cap::Provenance =
        serde_json::from_str(&serde_json::to_string(&first).unwrap()).unwrap();
    assert_eq!(reread.digest(), first.digest());
    assert_ne!(first.digest(), second.digest());

    let json = serde_json::to_value(&second).unwrap();
    assert_eq!(json["source"]["source"], "bridge");
    assert_eq!(json["act"], "link");
    let back: id_caps::creation_cap::Provenance = serde_json::from_value(json).unwrap();
    assert_eq!(back, second);
}

#[test]
fn quota_exhaustion_is_a_recorded_event_once_per_grant() {
    let held = cap(2);
    let mut ledger = CreationLedger::new();
    let req = request("gemini/captures", "capsule", CreationAct::Object);
    ledger.authorize(&held, &req, NOW).unwrap();
    ledger.authorize(&held, &req, NOW).unwrap();

    let Err(CreationDenial::QuotaExhausted(event)) = ledger.authorize(&held, &req, NOW + 5) else {
        panic!("third creation must hit the quota");
    };
    assert_eq!(event.grant, held.grant);
    assert_eq!(event.quota, 2);
    assert_eq!(event.used, 2);
    assert_eq!(event.at, NOW + 5);

    // Later refusals still carry the event but do not record it again.
    assert!(matches!(
        ledger.authorize(&held, &req, NOW + 6),
        Err(CreationDenial::QuotaExhausted(_))
    ));
    assert_eq!(ledger.exhaustion_events().len(), 1);
    assert_eq!(ledger.exhaustion_events()[0], event);
    assert_eq!(ledger.used(&held.grant), 2);
}

#[test]
fn zero_quota_creates_nothing() {
    let held = cap(0);
    let mut ledger = CreationLedger::new();
    let denial = ledger.authorize(
        &held,
        &request("gemini/captures", "capsule", CreationAct::Object),
        NOW,
    );
    assert!(matches!(denial, Err(CreationDenial::QuotaExhausted(_))));
    assert_eq!(ledger.exhaustion_events().len(), 1);
}

#[test]
fn attenuated_copies_share_their_grant_count() {
    let original = cap(3);
    let copy = original
        .attenuate(&Attenuation {
            quota: Some(3),
            kinds: Some(kinds(&["capsule"])),
            ..Attenuation::default()
        })
        .unwrap();
    assert_eq!(copy.grant, original.grant);
    assert_eq!(copy.namespace, original.namespace);
    assert_eq!(copy.holder, original.holder);

    let mut ledger = CreationLedger::new();
    let req = request("gemini/captures", "capsule", CreationAct::Object);
    ledger.authorize(&original, &req, NOW).unwrap();
    ledger.authorize(&copy, &req, NOW).unwrap();
    ledger.authorize(&original, &req, NOW).unwrap();
    assert!(matches!(
        ledger.authorize(&copy, &req, NOW),
        Err(CreationDenial::QuotaExhausted(_))
    ));
    assert_eq!(ledger.used(&original.grant), 3);

    // A separate grant with equal parameters has its own count.
    let other = CreationCap::issue(grant(3, 99)).unwrap();
    assert!(ledger.authorize(&other, &req, NOW).is_ok());
}

#[test]
fn attenuation_only_narrows() {
    let held = cap(10);

    assert_eq!(
        held.attenuate(&Attenuation {
            kinds: Some(BTreeSet::new()),
            ..Attenuation::default()
        }),
        Err(AttenuateError::NoKinds)
    );
    assert_eq!(
        held.attenuate(&Attenuation {
            kinds: Some(kinds(&["capsule", "page"])),
            ..Attenuation::default()
        }),
        Err(AttenuateError::KindNotHeld(kind("page")))
    );
    assert_eq!(
        held.attenuate(&Attenuation {
            rights: Some(CreationRights::NONE),
            ..Attenuation::default()
        }),
        Err(AttenuateError::NoRights)
    );
    assert!(matches!(
        held.attenuate(&Attenuation {
            quota: Some(11),
            ..Attenuation::default()
        }),
        Err(AttenuateError::LargerQuota {
            held: 10,
            requested: 11
        })
    ));
    assert!(matches!(
        held.attenuate(&Attenuation {
            expires_at: Some(EXPIRES + 1),
            ..Attenuation::default()
        }),
        Err(AttenuateError::LaterExpiry { .. })
    ));

    let objects_only = held
        .attenuate(&Attenuation {
            rights: Some(CreationRights::OBJECTS),
            ..Attenuation::default()
        })
        .unwrap();
    assert!(matches!(
        objects_only.attenuate(&Attenuation {
            rights: Some(CreationRights::ALL),
            ..Attenuation::default()
        }),
        Err(AttenuateError::RightsNotHeld { .. })
    ));

    // An empty attenuation keeps everything.
    assert_eq!(held.attenuate(&Attenuation::default()).unwrap(), held);
}

#[test]
fn expiry_is_at_or_after_the_instant() {
    let held = cap(10);
    let mut ledger = CreationLedger::new();
    let req = request("gemini/captures", "capsule", CreationAct::Object);
    assert!(!held.is_expired(EXPIRES - 1));
    assert!(held.is_expired(EXPIRES));
    assert!(ledger.authorize(&held, &req, EXPIRES - 1).is_ok());
    assert_eq!(
        ledger.authorize(&held, &req, EXPIRES),
        Err(CreationDenial::Expired {
            expires_at: EXPIRES,
            now: EXPIRES
        })
    );
    // Expiry is checked before the quota, so an expired cap raises no
    // exhaustion event.
    assert_eq!(ledger.exhaustion_events(), &[]);
}

#[test]
fn names_are_validated() {
    assert_eq!(Namespace::new(""), Err(NameError::Empty));
    assert_eq!(Namespace::new("a//b"), Err(NameError::EmptySegment));
    assert_eq!(Namespace::new("/a"), Err(NameError::EmptySegment));
    assert_eq!(Namespace::new("a b"), Err(NameError::BadChar(' ')));
    assert!(matches!(
        Namespace::new(&"a".repeat(MAX_NAMESPACE_LEN + 1)),
        Err(NameError::TooLong { .. })
    ));
    assert!(Namespace::new("world:abc/feeds.v1").is_ok());

    assert_eq!(ObjectKind::new("Capsule"), Err(NameError::BadChar('C')));
    assert_eq!(ObjectKind::new("a/b"), Err(NameError::BadChar('/')));
    assert!(matches!(
        ObjectKind::new(&"k".repeat(MAX_KIND_LEN + 1)),
        Err(NameError::TooLong { .. })
    ));
    assert!(ObjectKind::new("reply-v2.1").is_ok());

    // Deserialization goes through the same validation.
    assert!(serde_json::from_str::<Namespace>("\"a//b\"").is_err());
    assert!(serde_json::from_str::<ObjectKind>("\"BAD\"").is_err());
}

#[test]
fn rights_refuse_unknown_bits_and_form_a_subset_lattice() {
    assert_eq!(CreationRights::from_bits(0b100), None);
    assert_eq!(CreationRights::from_bits(0b11), Some(CreationRights::ALL));
    assert_eq!(
        CreationRights::OBJECTS.union(CreationRights::LINKS),
        CreationRights::ALL
    );
    assert!(CreationRights::ALL.contains(CreationRights::LINKS));
    assert!(!CreationRights::OBJECTS.contains(CreationRights::LINKS));
    assert!(CreationRights::OBJECTS.contains(CreationRights::NONE));
}

#[test]
fn cap_round_trips_through_serde() {
    let held = cap(4);
    let json = serde_json::to_string(&held).unwrap();
    let back: CreationCap = serde_json::from_str(&json).unwrap();
    assert_eq!(back, held);
}
