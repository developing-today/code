//! Contract tests for `id_caps::creation_cap` against `WANTS_PROTOCOL.md`.
//!
//! Tracks the drift gap where `creation_cap` (#18845 slice 1, IDEA-0487) is a
//! public `id-caps` module defining curator creation capabilities (scoped
//! `Namespace`, `ObjectKind`, `CreationRights`, SHA-256 `GrantId`, monotonic
//! `Attenuation`, travelling `Provenance` with `SourceEvent` and digest, and
//! per-grant `CreationLedger` quota enforcement with visible `QuotaExhausted`
//! events) while `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` has zero mentions
//! of `creation_cap`.

use std::collections::BTreeSet;

use id_caps::creation_cap::{
    AttenuateError, Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant,
    CreationLedger, CreationRequest, CreationRights, GrantId, IssueError, MAX_KIND_LEN,
    MAX_NAMESPACE_LEN, NameError, Namespace, ObjectKind, Provenance, QuotaExhausted, SourceEvent,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn make_kind(name: &str) -> Result<ObjectKind, NameError> {
    ObjectKind::new(name)
}

fn make_ns(name: &str) -> Result<Namespace, NameError> {
    Namespace::new(name)
}

fn make_kinds(names: &[&str]) -> Result<BTreeSet<ObjectKind>, NameError> {
    let mut set = BTreeSet::new();
    for name in names {
        set.insert(ObjectKind::new(name)?);
    }
    Ok(set)
}

fn sample_grant(nonce: u64) -> Result<CreationGrant, NameError> {
    Ok(CreationGrant {
        holder: String::from("curator.gemini-viewer"),
        namespace: make_ns("world/curated:notes")?,
        kinds: make_kinds(&["article", "citation"])?,
        rights: CreationRights::ALL,
        quota: 3,
        expires_at: 2_000,
        nonce,
    })
}

fn sample_fetch_source() -> SourceEvent {
    SourceEvent::Fetch {
        url: String::from("gemini://example.invalid/notes/1"),
        capture: [0xAB; 32],
    }
}

fn sample_bridge_source() -> SourceEvent {
    SourceEvent::Bridge {
        network: String::from("irc.libera.chat"),
        message_id: String::from("msg-001"),
    }
}

#[test]
fn namespace_validation_enforces_length_charset_and_segments() -> TestResult {
    assert_eq!(MAX_NAMESPACE_LEN, 128);
    let ok = Namespace::new("World_1/Sub-2:Item.3")?;
    assert_eq!(ok.as_str(), "World_1/Sub-2:Item.3");
    assert_eq!(format!("{ok}"), "World_1/Sub-2:Item.3");

    let exact_max = "a".repeat(MAX_NAMESPACE_LEN);
    assert_eq!(
        Namespace::new(&exact_max)?.as_str().len(),
        MAX_NAMESPACE_LEN
    );

    let too_long = "a".repeat(MAX_NAMESPACE_LEN + 1);
    assert_eq!(
        Namespace::new(&too_long),
        Err(NameError::TooLong {
            len: MAX_NAMESPACE_LEN + 1,
            max: MAX_NAMESPACE_LEN,
        })
    );
    assert_eq!(Namespace::new(""), Err(NameError::Empty));
    assert_eq!(Namespace::new("bad space"), Err(NameError::BadChar(' ')));
    assert_eq!(Namespace::new("/leading"), Err(NameError::EmptySegment));
    assert_eq!(Namespace::new("trailing/"), Err(NameError::EmptySegment));
    assert_eq!(Namespace::new("a//b"), Err(NameError::EmptySegment));

    let roundtrip: Namespace = serde_json::from_str(&serde_json::to_string(&ok)?)?;
    assert_eq!(roundtrip, ok);
    let invalid_json: Result<Namespace, _> = serde_json::from_str("\"a//b\"");
    assert!(invalid_json.is_err());

    let raw: String = ok.into();
    assert_eq!(raw, "World_1/Sub-2:Item.3");
    assert_eq!(Namespace::try_from(raw)?.as_str(), "World_1/Sub-2:Item.3");
    Ok(())
}

#[test]
fn object_kind_validation_enforces_lowercase_charset_and_length() -> TestResult {
    assert_eq!(MAX_KIND_LEN, 64);
    let ok = ObjectKind::new("note.v1_alpha-2")?;
    assert_eq!(ok.as_str(), "note.v1_alpha-2");
    assert_eq!(format!("{ok}"), "note.v1_alpha-2");

    let exact_max = "k".repeat(MAX_KIND_LEN);
    assert_eq!(ObjectKind::new(&exact_max)?.as_str().len(), MAX_KIND_LEN);

    let too_long = "k".repeat(MAX_KIND_LEN + 1);
    assert_eq!(
        ObjectKind::new(&too_long),
        Err(NameError::TooLong {
            len: MAX_KIND_LEN + 1,
            max: MAX_KIND_LEN,
        })
    );
    assert_eq!(ObjectKind::new(""), Err(NameError::Empty));
    assert_eq!(ObjectKind::new("Upper"), Err(NameError::BadChar('U')));
    assert_eq!(ObjectKind::new("a/b"), Err(NameError::BadChar('/')));
    assert_eq!(ObjectKind::new("a:b"), Err(NameError::BadChar(':')));

    let roundtrip: ObjectKind = serde_json::from_str(&serde_json::to_string(&ok)?)?;
    assert_eq!(roundtrip, ok);
    let invalid_json: Result<ObjectKind, _> = serde_json::from_str("\"BadKind\"");
    assert!(invalid_json.is_err());
    Ok(())
}

#[test]
fn creation_rights_bit_arithmetic_and_act_mapping() {
    assert_eq!(CreationRights::NONE.bits(), 0);
    assert_eq!(CreationRights::OBJECTS.bits(), 0b01);
    assert_eq!(CreationRights::LINKS.bits(), 0b10);
    assert_eq!(CreationRights::ALL.bits(), 0b11);

    assert_eq!(CreationRights::from_bits(0), Some(CreationRights::NONE));
    assert_eq!(
        CreationRights::from_bits(0b01),
        Some(CreationRights::OBJECTS)
    );
    assert_eq!(CreationRights::from_bits(0b10), Some(CreationRights::LINKS));
    assert_eq!(CreationRights::from_bits(0b11), Some(CreationRights::ALL));
    assert_eq!(CreationRights::from_bits(0b100), None);
    assert_eq!(CreationRights::from_bits(u8::MAX), None);

    assert_eq!(
        CreationRights::OBJECTS.union(CreationRights::LINKS),
        CreationRights::ALL
    );
    assert!(CreationRights::ALL.contains(CreationRights::OBJECTS));
    assert!(CreationRights::ALL.contains(CreationRights::LINKS));
    assert!(!CreationRights::OBJECTS.contains(CreationRights::LINKS));
    assert!(!CreationRights::NONE.contains(CreationRights::OBJECTS));
    assert!(CreationRights::NONE.contains(CreationRights::NONE));

    assert_eq!(CreationAct::Object.right(), CreationRights::OBJECTS);
    assert_eq!(CreationAct::Link.right(), CreationRights::LINKS);
}

#[test]
fn issue_validates_inputs_and_derives_deterministic_nonce_sensitive_grant_id() -> TestResult {
    let mut empty_holder = sample_grant(1)?;
    empty_holder.holder = String::new();
    assert_eq!(
        CreationCap::issue(empty_holder),
        Err(IssueError::EmptyHolder)
    );

    let mut no_kinds = sample_grant(1)?;
    no_kinds.kinds.clear();
    assert_eq!(CreationCap::issue(no_kinds), Err(IssueError::NoKinds));

    let mut no_rights = sample_grant(1)?;
    no_rights.rights = CreationRights::NONE;
    assert_eq!(CreationCap::issue(no_rights), Err(IssueError::NoRights));

    let cap_a = CreationCap::issue(sample_grant(42)?)?;
    let cap_a_repeat = CreationCap::issue(sample_grant(42)?)?;
    let cap_b = CreationCap::issue(sample_grant(43)?)?;

    assert_eq!(cap_a.grant, cap_a_repeat.grant);
    assert_ne!(cap_a.grant, cap_b.grant);
    assert_eq!(format!("{}", cap_a.grant).len(), 64);

    assert!(!cap_a.is_expired(1_999));
    assert!(cap_a.is_expired(2_000));
    assert!(cap_a.is_expired(2_500));

    let grant_zero = GrantId([0u8; 32]);
    assert_eq!(format!("{grant_zero}"), "0".repeat(64));
    Ok(())
}

#[test]
fn attenuation_is_strictly_monotonic_and_preserves_grant_identity() -> TestResult {
    let root = CreationCap::issue(sample_grant(7)?)?;

    let unchanged = root.attenuate(&Attenuation::default())?;
    assert_eq!(unchanged, root);

    let narrowed = root.attenuate(&Attenuation {
        kinds: Some(make_kinds(&["article"])?),
        rights: Some(CreationRights::OBJECTS),
        quota: Some(2),
        expires_at: Some(1_500),
    })?;
    assert_eq!(narrowed.grant, root.grant);
    assert_eq!(narrowed.holder, root.holder);
    assert_eq!(narrowed.namespace, root.namespace);
    assert_eq!(narrowed.kinds, make_kinds(&["article"])?);
    assert_eq!(narrowed.rights, CreationRights::OBJECTS);
    assert_eq!(narrowed.quota, 2);
    assert_eq!(narrowed.expires_at, 1_500);

    assert_eq!(
        root.attenuate(&Attenuation {
            kinds: Some(BTreeSet::new()),
            ..Attenuation::default()
        }),
        Err(AttenuateError::NoKinds)
    );
    assert_eq!(
        root.attenuate(&Attenuation {
            kinds: Some(make_kinds(&["article", "ungranted"])?),
            ..Attenuation::default()
        }),
        Err(AttenuateError::KindNotHeld(make_kind("ungranted")?))
    );
    assert_eq!(
        root.attenuate(&Attenuation {
            rights: Some(CreationRights::NONE),
            ..Attenuation::default()
        }),
        Err(AttenuateError::NoRights)
    );
    assert_eq!(
        narrowed.attenuate(&Attenuation {
            rights: Some(CreationRights::LINKS),
            ..Attenuation::default()
        }),
        Err(AttenuateError::RightsNotHeld {
            held: CreationRights::OBJECTS,
            requested: CreationRights::LINKS,
        })
    );
    assert_eq!(
        narrowed.attenuate(&Attenuation {
            quota: Some(3),
            ..Attenuation::default()
        }),
        Err(AttenuateError::LargerQuota {
            held: 2,
            requested: 3,
        })
    );
    assert_eq!(
        narrowed.attenuate(&Attenuation {
            expires_at: Some(1_501),
            ..Attenuation::default()
        }),
        Err(AttenuateError::LaterExpiry {
            held: 1_500,
            requested: 1_501,
        })
    );
    Ok(())
}

#[test]
fn ledger_enforces_fixed_check_order_and_refusals_do_not_consume_quota() -> TestResult {
    let cap = CreationCap::issue(CreationGrant {
        holder: String::from("curator.irc-bridge"),
        namespace: make_ns("world/chat")?,
        kinds: make_kinds(&["message"])?,
        rights: CreationRights::OBJECTS,
        quota: 0,
        expires_at: 1_000,
        nonce: 9,
    })?;
    let mut ledger = CreationLedger::new();

    let all_bad = CreationRequest {
        namespace: make_ns("world/other")?,
        kind: make_kind("other")?,
        act: CreationAct::Link,
        source: sample_bridge_source(),
    };
    assert_eq!(
        ledger.authorize(&cap, &all_bad, 1_000),
        Err(CreationDenial::Expired {
            expires_at: 1_000,
            now: 1_000,
        })
    );
    assert_eq!(
        ledger.authorize(&cap, &all_bad, 999),
        Err(CreationDenial::WrongNamespace {
            held: make_ns("world/chat")?,
            requested: make_ns("world/other")?,
        })
    );

    let bad_kind_and_act = CreationRequest {
        namespace: make_ns("world/chat")?,
        kind: make_kind("other")?,
        act: CreationAct::Link,
        source: sample_bridge_source(),
    };
    assert_eq!(
        ledger.authorize(&cap, &bad_kind_and_act, 999),
        Err(CreationDenial::KindNotGranted(make_kind("other")?))
    );

    let bad_act = CreationRequest {
        namespace: make_ns("world/chat")?,
        kind: make_kind("message")?,
        act: CreationAct::Link,
        source: sample_bridge_source(),
    };
    assert_eq!(
        ledger.authorize(&cap, &bad_act, 999),
        Err(CreationDenial::ActNotGranted(CreationAct::Link))
    );

    assert_eq!(ledger.used(&cap.grant), 0);
    assert!(ledger.exhaustion_events().is_empty());

    let valid_shape = CreationRequest {
        namespace: make_ns("world/chat")?,
        kind: make_kind("message")?,
        act: CreationAct::Object,
        source: sample_bridge_source(),
    };
    let expected_event = QuotaExhausted {
        grant: cap.grant,
        holder: String::from("curator.irc-bridge"),
        namespace: make_ns("world/chat")?,
        quota: 0,
        used: 0,
        at: 999,
    };
    assert_eq!(
        ledger.authorize(&cap, &valid_shape, 999),
        Err(CreationDenial::QuotaExhausted(expected_event.clone()))
    );
    assert_eq!(ledger.exhaustion_events(), &[expected_event]);
    assert_eq!(ledger.used(&cap.grant), 0);
    Ok(())
}

#[test]
fn attenuated_copy_shares_grant_quota_and_records_first_exhaustion_once() -> TestResult {
    let root = CreationCap::issue(sample_grant(101)?)?;
    let child = root.attenuate(&Attenuation {
        kinds: Some(make_kinds(&["article"])?),
        rights: Some(CreationRights::OBJECTS),
        quota: Some(2),
        expires_at: None,
    })?;
    let mut ledger = CreationLedger::new();

    let req_article = CreationRequest {
        namespace: make_ns("world/curated:notes")?,
        kind: make_kind("article")?,
        act: CreationAct::Object,
        source: sample_fetch_source(),
    };
    let req_citation = CreationRequest {
        namespace: make_ns("world/curated:notes")?,
        kind: make_kind("citation")?,
        act: CreationAct::Link,
        source: sample_bridge_source(),
    };

    let p1 = ledger.authorize(&child, &req_article, 1_100)?;
    assert_eq!(p1.sequence, 1);
    assert_eq!(p1.grant, root.grant);
    assert_eq!(p1.created_at, 1_100);

    let p2 = ledger.authorize(&root, &req_citation, 1_101)?;
    assert_eq!(p2.sequence, 2);
    assert_eq!(ledger.used(&root.grant), 2);
    assert_ne!(p1.digest(), p2.digest());

    // Child cap has quota=2 and grant already has used=2 -> exhausted!
    let child_exhaust = ledger.authorize(&child, &req_article, 1_102);
    let expected_first = QuotaExhausted {
        grant: root.grant,
        holder: root.holder.clone(),
        namespace: root.namespace.clone(),
        quota: 2,
        used: 2,
        at: 1_102,
    };
    assert_eq!(
        child_exhaust,
        Err(CreationDenial::QuotaExhausted(expected_first.clone()))
    );
    assert_eq!(ledger.exhaustion_events(), &[expected_first.clone()]);

    // Root cap still has quota=3, so 3rd creation succeeds.
    let p3 = ledger.authorize(&root, &req_citation, 1_103)?;
    assert_eq!(p3.sequence, 3);
    assert_eq!(ledger.used(&root.grant), 3);

    // 4th creation exhausts root cap, but ledger keeps only the first exhaustion event per grant.
    let root_exhaust = ledger.authorize(&root, &req_citation, 1_104);
    assert_eq!(
        root_exhaust,
        Err(CreationDenial::QuotaExhausted(QuotaExhausted {
            grant: root.grant,
            holder: root.holder.clone(),
            namespace: root.namespace.clone(),
            quota: 3,
            used: 3,
            at: 1_104,
        }))
    );
    assert_eq!(ledger.exhaustion_events().len(), 1);
    assert_eq!(ledger.exhaustion_events(), &[expected_first]);
    Ok(())
}

#[test]
fn provenance_serde_and_digest_are_stable_and_source_event_tagged() -> TestResult {
    let cap = CreationCap::issue(sample_grant(55)?)?;
    let mut ledger = CreationLedger::new();
    let req = CreationRequest {
        namespace: make_ns("world/curated:notes")?,
        kind: make_kind("article")?,
        act: CreationAct::Object,
        source: sample_fetch_source(),
    };
    let prov = ledger.authorize(&cap, &req, 1_234)?;
    let digest_a = prov.digest();
    let digest_b = prov.digest();
    assert_eq!(digest_a, digest_b);

    let json = serde_json::to_string(&prov)?;
    assert!(json.contains("\"source\":\"fetch\""));
    assert!(json.contains("\"act\":\"object\""));
    let roundtrip: Provenance = serde_json::from_str(&json)?;
    assert_eq!(roundtrip, prov);
    assert_eq!(roundtrip.digest(), digest_a);

    let bridge_json = serde_json::to_string(&sample_bridge_source())?;
    assert!(bridge_json.contains("\"source\":\"bridge\""));
    let bridge_rt: SourceEvent = serde_json::from_str(&bridge_json)?;
    assert_eq!(bridge_rt, sample_bridge_source());
    Ok(())
}
