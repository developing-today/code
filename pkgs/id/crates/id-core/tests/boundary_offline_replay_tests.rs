//! Defensive offline-replay verification tests for `id_core::boundary`
//! (Refs #5683, #7782).
//!
//! Exercises declaration validation boundaries (empty enforcement, version 0,
//! whitespace-only identities), `DeclarationId` determinism and field
//! sensitivity, strict serde tamper/unknown-field rejection, monotone
//! `ensure_supersedes` checks, three-way `effective` narrowing across
//! enforcement/severity/assurance/sources, conflict attribution
//! (`CapabilityMismatch`, `NoCommonEvidenceSource`, `EnabledWithoutEnforcement`,
//! three-way `NoCommonEnforcement`), disabled/empty inert composition, and
//! current `subject_class` composition behavior.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::boundary::{
    ActorId, AssuranceLevel, BoundaryDeclaration, BoundaryDeclarationBody, CapabilityKind,
    DeclarationError, EffectiveBoundary, EffectiveConflict, EnforcementPoint, EvidenceRequirement,
    FailureBehaviour, ListVersionRef, ScopeRef, SubjectClass, effective,
};

fn make_body(
    scope: ScopeRef,
    enabled: bool,
    enforcement: &[EnforcementPoint],
) -> BoundaryDeclarationBody {
    BoundaryDeclarationBody {
        capability: CapabilityKind::Residency,
        scope,
        subject_class: SubjectClass::User,
        evidence_req: EvidenceRequirement {
            minimum_assurance: AssuranceLevel::SelfDeclared,
            accepted_sources: BTreeSet::new(),
        },
        enforcement: enforcement.iter().copied().collect(),
        failure: FailureBehaviour::Deny,
        data_ref: None,
        enabled,
        version: 1,
        declared_by: ActorId("operator".to_owned()),
        declared_at: 1_763_424_000,
    }
}

fn str_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().copied().map(str::to_owned).collect()
}

#[test]
fn offline_replay_validation_rejects_zero_version_empty_enforcement_and_blank_identities() {
    let err = BoundaryDeclaration::new(make_body(
        ScopeRef::Server("srv-1".to_owned()),
        true,
        &[],
    ))
    .unwrap_err();
    assert_eq!(err, DeclarationError::EnabledWithoutEnforcement);

    let mut zero_ver = make_body(
        ScopeRef::Server("srv-1".to_owned()),
        false,
        &[EnforcementPoint::Login],
    );
    zero_ver.version = 0;
    assert_eq!(
        BoundaryDeclaration::new(zero_ver).unwrap_err(),
        DeclarationError::InvalidVersion
    );

    for blank_scope in [
        ScopeRef::Server(String::new()),
        ScopeRef::World("   \t".to_owned()),
        ScopeRef::Account("\n".to_owned()),
    ] {
        assert_eq!(
            BoundaryDeclaration::new(make_body(blank_scope, false, &[])).unwrap_err(),
            DeclarationError::EmptyIdentity("scope")
        );
    }

    let mut blank_actor = make_body(ScopeRef::Server("srv-1".to_owned()), false, &[]);
    blank_actor.declared_by = ActorId("  ".to_owned());
    assert_eq!(
        BoundaryDeclaration::new(blank_actor).unwrap_err(),
        DeclarationError::EmptyIdentity("declared_by")
    );

    let mut blank_list = make_body(ScopeRef::Server("srv-1".to_owned()), false, &[]);
    blank_list.data_ref = Some(ListVersionRef {
        id: " \t ".to_owned(),
        version: 1,
    });
    assert_eq!(
        BoundaryDeclaration::new(blank_list).unwrap_err(),
        DeclarationError::EmptyIdentity("data_ref")
    );

    // Default declaration is inert and round-trips cleanly.
    let default_decl = BoundaryDeclaration::default();
    assert!(!default_decl.is_enabled());
    assert!(default_decl.body.enforcement.is_empty());
    let json = serde_json::to_string(&default_decl).expect("serialize default");
    let decoded: BoundaryDeclaration =
        serde_json::from_str(&json).expect("deserialize default");
    assert_eq!(decoded, default_decl);
}

#[test]
fn offline_replay_declaration_id_hex_display_determinism_and_field_sensitivity() {
    let base_body = make_body(
        ScopeRef::Server("srv-1".to_owned()),
        true,
        &[EnforcementPoint::Login],
    );
    let base = BoundaryDeclaration::new(base_body.clone()).expect("valid base");
    let hex = base.id.to_hex();
    assert_eq!(hex.len(), 64);
    assert!(hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    assert_eq!(format!("{}", base.id), hex);
    assert_eq!(base.id.as_bytes().len(), 32);

    let mut variants = Vec::new();

    let mut cap_changed = base_body.clone();
    cap_changed.capability = CapabilityKind::Sanctions;
    variants.push(BoundaryDeclaration::new(cap_changed).expect("cap"));

    let mut subj_changed = base_body.clone();
    subj_changed.subject_class = SubjectClass::Org;
    variants.push(BoundaryDeclaration::new(subj_changed).expect("subj"));

    let mut assurance_changed = base_body.clone();
    assurance_changed.evidence_req.minimum_assurance = AssuranceLevel::ProviderVerified;
    variants.push(BoundaryDeclaration::new(assurance_changed).expect("assurance"));

    let mut source_changed = base_body.clone();
    source_changed.evidence_req.accepted_sources = str_set(&["provider-a"]);
    variants.push(BoundaryDeclaration::new(source_changed).expect("sources"));

    let mut data_ref_changed = base_body.clone();
    data_ref_changed.data_ref = Some(ListVersionRef {
        id: "sanctions-list".to_owned(),
        version: 4,
    });
    variants.push(BoundaryDeclaration::new(data_ref_changed).expect("data_ref"));

    let mut ts_changed = base_body.clone();
    ts_changed.declared_at += 1;
    variants.push(BoundaryDeclaration::new(ts_changed).expect("declared_at"));

    let mut ver_changed = base_body;
    ver_changed.version = 2;
    variants.push(BoundaryDeclaration::new(ver_changed).expect("version"));

    let mut seen = BTreeSet::from([base.id]);
    for variant in variants {
        assert!(seen.insert(variant.id), "duplicate id for distinct body");
    }
}

#[test]
fn offline_replay_serde_rejects_tampered_id_body_and_unknown_wire_fields() {
    let mut body = make_body(
        ScopeRef::World("world-alpha".to_owned()),
        true,
        &[EnforcementPoint::Login, EnforcementPoint::RelayTransit],
    );
    body.capability = CapabilityKind::Sanctions;
    body.evidence_req = EvidenceRequirement {
        minimum_assurance: AssuranceLevel::OrgAttested,
        accepted_sources: str_set(&["issuer-1", "issuer-2"]),
    };
    body.data_ref = Some(ListVersionRef {
        id: "ofac-2026".to_owned(),
        version: 7,
    });
    let decl = BoundaryDeclaration::new(body).expect("valid declaration");

    // Clean round-trip succeeds.
    let wire = serde_json::to_value(&decl).expect("serialize declaration");
    let decoded: BoundaryDeclaration =
        serde_json::from_value(wire.clone()).expect("deserialize valid");
    assert_eq!(decoded, decl);

    // Unknown top-level wire field is rejected.
    let mut extra_top = wire.clone();
    extra_top
        .as_object_mut()
        .expect("object")
        .insert("unexpected".to_owned(), serde_json::json!(1));
    assert!(serde_json::from_value::<BoundaryDeclaration>(extra_top).is_err());

    // Unknown body field is rejected.
    let mut extra_body = wire.clone();
    extra_body["body"]
        .as_object_mut()
        .expect("body object")
        .insert("bypass".to_owned(), serde_json::json!(true));
    assert!(serde_json::from_value::<BoundaryDeclaration>(extra_body).is_err());

    // Mutating declared_at under the original id is rejected.
    let mut tampered_ts = wire.clone();
    tampered_ts["body"]["declared_at"] = serde_json::json!(1_763_424_001);
    assert!(serde_json::from_value::<BoundaryDeclaration>(tampered_ts).is_err());

    // Mutating enforcement to empty while enabled is rejected.
    let mut empty_enf = wire;
    empty_enf["body"]["enforcement"] = serde_json::json!([]);
    assert!(serde_json::from_value::<BoundaryDeclaration>(empty_enf).is_err());
}

#[test]
fn offline_replay_ensure_supersedes_enforces_scope_capability_and_strict_version_monotonicity() {
    let v1 = BoundaryDeclaration::new(make_body(
        ScopeRef::Server("srv-1".to_owned()),
        true,
        &[EnforcementPoint::Login],
    ))
    .expect("v1");

    let mut v2_body = v1.body.clone();
    v2_body.version = 2;
    let v2 = BoundaryDeclaration::new(v2_body).expect("v2");

    let mut v5_body = v1.body.clone();
    v5_body.version = 5;
    let v5 = BoundaryDeclaration::new(v5_body).expect("v5");

    assert!(v2.ensure_supersedes(&v1).is_ok());
    assert!(v5.ensure_supersedes(&v2).is_ok());

    // Equal and regressed versions fail with InvalidVersion.
    assert_eq!(
        v1.ensure_supersedes(&v1).unwrap_err(),
        DeclarationError::InvalidVersion
    );
    assert_eq!(
        v1.ensure_supersedes(&v2).unwrap_err(),
        DeclarationError::InvalidVersion
    );

    // Changing scope kind, scope id, or capability fails with NotASuccessor.
    let mut world_same_id = v2.body.clone();
    world_same_id.scope = ScopeRef::World("srv-1".to_owned());
    let world_decl = BoundaryDeclaration::new(world_same_id).expect("world");
    assert_eq!(
        world_decl.ensure_supersedes(&v1).unwrap_err(),
        DeclarationError::NotASuccessor
    );

    let mut other_server = v2.body.clone();
    other_server.scope = ScopeRef::Server("srv-2".to_owned());
    let other_server_decl = BoundaryDeclaration::new(other_server).expect("srv-2");
    assert_eq!(
        other_server_decl.ensure_supersedes(&v1).unwrap_err(),
        DeclarationError::NotASuccessor
    );

    let mut other_cap = v2.body;
    other_cap.capability = CapabilityKind::Network;
    let other_cap_decl = BoundaryDeclaration::new(other_cap).expect("network");
    assert_eq!(
        other_cap_decl.ensure_supersedes(&v1).unwrap_err(),
        DeclarationError::NotASuccessor
    );
}

#[test]
fn offline_replay_effective_three_way_narrowing_severity_assurance_and_sources() {
    assert!(FailureBehaviour::Warn.severity() < FailureBehaviour::StepUp.severity());
    assert!(FailureBehaviour::StepUp.severity() < FailureBehaviour::Quarantine.severity());
    assert!(FailureBehaviour::Quarantine.severity() < FailureBehaviour::Deny.severity());

    let mut server_body = make_body(
        ScopeRef::Server("srv-main".to_owned()),
        true,
        &[
            EnforcementPoint::AccountCreation,
            EnforcementPoint::Login,
            EnforcementPoint::WorldMembership,
        ],
    );
    server_body.failure = FailureBehaviour::Warn;
    server_body.evidence_req = EvidenceRequirement {
        minimum_assurance: AssuranceLevel::SelfDeclared,
        accepted_sources: BTreeSet::new(),
    };
    let server_decl = BoundaryDeclaration::new(server_body).expect("server");

    let mut world_body = make_body(
        ScopeRef::World("world-1".to_owned()),
        true,
        &[EnforcementPoint::Login, EnforcementPoint::WorldMembership],
    );
    world_body.failure = FailureBehaviour::StepUp;
    world_body.evidence_req = EvidenceRequirement {
        minimum_assurance: AssuranceLevel::OrgAttested,
        accepted_sources: str_set(&["prov-a", "prov-b"]),
    };
    let world_decl = BoundaryDeclaration::new(world_body).expect("world");

    let mut user_body = make_body(
        ScopeRef::Account("alice".to_owned()),
        true,
        &[EnforcementPoint::Login, EnforcementPoint::BlobStorage],
    );
    user_body.failure = FailureBehaviour::Quarantine;
    user_body.evidence_req = EvidenceRequirement {
        minimum_assurance: AssuranceLevel::ProviderVerified,
        accepted_sources: str_set(&["prov-b", "prov-c"]),
    };
    let user_decl = BoundaryDeclaration::new(user_body).expect("user");

    let eff =
        effective(Some(&server_decl), Some(&world_decl), Some(&user_decl)).expect("composes");
    assert_eq!(eff.capability, Some(CapabilityKind::Residency));
    assert_eq!(eff.enforcement, BTreeSet::from([EnforcementPoint::Login]));
    assert_eq!(eff.failure, Some(FailureBehaviour::Quarantine));
    assert_eq!(eff.minimum_assurance, Some(AssuranceLevel::ProviderVerified));
    assert_eq!(eff.accepted_sources, str_set(&["prov-b"]));

    // Verify EvidenceRequirement::accepts semantics on unrestricted vs restricted sets.
    let unrestricted = EvidenceRequirement {
        minimum_assurance: AssuranceLevel::OrgAttested,
        accepted_sources: BTreeSet::new(),
    };
    assert!(unrestricted.accepts(AssuranceLevel::OrgAttested, "any-source"));
    assert!(!unrestricted.accepts(AssuranceLevel::SelfDeclared, "any-source"));
}

#[test]
fn offline_replay_effective_conflicts_capability_mismatch_disjoint_sources_and_empty_enforcement() {
    let mut server_body = make_body(
        ScopeRef::Server("srv-1".to_owned()),
        true,
        &[EnforcementPoint::Login],
    );
    server_body.evidence_req.accepted_sources = BTreeSet::new();
    let server_decl = BoundaryDeclaration::new(server_body).expect("server");

    // 1. CapabilityMismatch names the conflicting participant's scope.
    let mut citizenship_body = make_body(
        ScopeRef::World("world-cit".to_owned()),
        true,
        &[EnforcementPoint::Login],
    );
    citizenship_body.capability = CapabilityKind::Citizenship;
    let citizenship_decl = BoundaryDeclaration::new(citizenship_body).expect("citizenship");
    assert_eq!(
        effective(Some(&server_decl), Some(&citizenship_decl), None).unwrap_err(),
        EffectiveConflict::CapabilityMismatch {
            scope: ScopeRef::World("world-cit".to_owned()),
        }
    );

    // 2. NoCommonEvidenceSource tracks the first restricted scope as `wider`.
    let mut world_body = make_body(
        ScopeRef::World("world-a".to_owned()),
        true,
        &[EnforcementPoint::Login],
    );
    world_body.evidence_req.accepted_sources = str_set(&["prov-a"]);
    let world_decl = BoundaryDeclaration::new(world_body).expect("world");

    let mut user_body = make_body(
        ScopeRef::Account("bob".to_owned()),
        true,
        &[EnforcementPoint::Login],
    );
    user_body.evidence_req.accepted_sources = str_set(&["prov-b"]);
    let user_decl = BoundaryDeclaration::new(user_body).expect("user");

    assert_eq!(
        effective(Some(&server_decl), Some(&world_decl), Some(&user_decl)).unwrap_err(),
        EffectiveConflict::NoCommonEvidenceSource {
            denying: ScopeRef::Account("bob".to_owned()),
            wider: ScopeRef::World("world-a".to_owned()),
        }
    );

    // 3. Enabled declaration mutated post-construction to empty enforcement is refused.
    let mut mutated = server_decl;
    mutated.body.enforcement.clear();
    assert_eq!(
        effective(Some(&mutated), None, None).unwrap_err(),
        EffectiveConflict::EnabledWithoutEnforcement {
            scope: ScopeRef::Server("srv-1".to_owned()),
        }
    );
}

#[test]
fn offline_replay_effective_disabled_and_empty_participants_yield_inert_boundary() {
    let inert = EffectiveBoundary {
        capability: None,
        enforcement: BTreeSet::new(),
        failure: None,
        minimum_assurance: None,
        accepted_sources: BTreeSet::new(),
    };
    assert_eq!(effective(None, None, None).expect("empty"), inert);

    let disabled_server = BoundaryDeclaration::new(make_body(
        ScopeRef::Server("srv-1".to_owned()),
        false,
        &[EnforcementPoint::AccountCreation],
    ))
    .expect("disabled server");
    let mut disabled_world_body = make_body(
        ScopeRef::World("world-1".to_owned()),
        false,
        &[EnforcementPoint::BlobStorage],
    );
    disabled_world_body.capability = CapabilityKind::Sanctions;
    let disabled_world = BoundaryDeclaration::new(disabled_world_body).expect("disabled world");

    assert_eq!(
        effective(Some(&disabled_server), Some(&disabled_world), None).expect("all disabled"),
        inert
    );

    // Disabled middle participant with a different capability does not block
    // enabled server + user composition.
    let enabled_server = BoundaryDeclaration::new(make_body(
        ScopeRef::Server("srv-1".to_owned()),
        true,
        &[EnforcementPoint::Login],
    ))
    .expect("enabled server");
    let enabled_user = BoundaryDeclaration::new(make_body(
        ScopeRef::Account("alice".to_owned()),
        true,
        &[EnforcementPoint::Login],
    ))
    .expect("enabled user");
    let composed = effective(
        Some(&enabled_server),
        Some(&disabled_world),
        Some(&enabled_user),
    )
    .expect("disabled world skipped");
    assert_eq!(composed.capability, Some(CapabilityKind::Residency));
    assert_eq!(
        composed.enforcement,
        BTreeSet::from([EnforcementPoint::Login])
    );
}

#[test]
fn offline_replay_effective_three_way_enforcement_conflict_and_subject_class_behavior() {
    // 3-way narrowing conflict: server={AccountCreation, Login}, world={Login},
    // user={AccountCreation} -> user empties the narrowed intersection.
    let server_decl = BoundaryDeclaration::new(make_body(
        ScopeRef::Server("srv-1".to_owned()),
        true,
        &[EnforcementPoint::AccountCreation, EnforcementPoint::Login],
    ))
    .expect("server");
    let world_decl = BoundaryDeclaration::new(make_body(
        ScopeRef::World("world-1".to_owned()),
        true,
        &[EnforcementPoint::Login],
    ))
    .expect("world");
    let user_decl = BoundaryDeclaration::new(make_body(
        ScopeRef::Account("alice".to_owned()),
        true,
        &[EnforcementPoint::AccountCreation],
    ))
    .expect("user");

    assert_eq!(
        effective(Some(&server_decl), Some(&world_decl), Some(&user_decl)).unwrap_err(),
        EffectiveConflict::NoCommonEnforcement {
            denying: ScopeRef::Account("alice".to_owned()),
            wider: ScopeRef::Server("srv-1".to_owned()),
            point: EnforcementPoint::Login,
        }
    );

    // Documents current effective() behavior: distinct subject_class values
    // under the same capability and shared enforcement currently compose without
    // error because effective() does not check subject_class.
    let mut server_subject_world = make_body(
        ScopeRef::World("world-srv-subj".to_owned()),
        true,
        &[EnforcementPoint::Login],
    );
    server_subject_world.subject_class = SubjectClass::Server;
    let world_srv_subj = BoundaryDeclaration::new(server_subject_world).expect("world");
    let eff = effective(Some(&server_decl), Some(&world_srv_subj), None)
        .expect("current effective ignores subject_class");
    assert_eq!(eff.enforcement, BTreeSet::from([EnforcementPoint::Login]));
}
