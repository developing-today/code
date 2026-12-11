use note_submission::{
    classify, content_sha256, submit, submit_with_declaration, Classification, IdNativeEligibility,
    MemoryStore, NoteClass, PlacementDeclaration, Provenance, ProvenanceSpan, RoutingContext,
    SensitivityCeiling, SensitivityTier, SubmissionStore, ID_GRAPH_DESTINATION,
};

fn prov(body: &str) -> Provenance {
    Provenance {
        source_system: "agent".to_string(),
        machine: "host".to_string(),
        captured_at: "2026-12-09T00:00:00Z".to_string(),
        author: "drew".to_string(),
        owner: "drew".to_string(),
        spans: vec![ProvenanceSpan {
            source: "draft.md".to_string(),
            byte_range: None,
            content_sha256: content_sha256(body),
        }],
    }
}

#[test]
fn undeclared_submission_fails_closed_as_stays_staged() {
    let mut store = MemoryStore::default();
    let body = "undeclared".to_string();
    submit(
        &mut store,
        "s1",
        body.clone(),
        prov(&body),
        SensitivityCeiling::Internal,
        "2026-12-09T00:00:00Z",
    )
    .unwrap();
    let verdict = classify(store.submission("s1").unwrap(), &RoutingContext::default());
    assert!(matches!(
        verdict,
        Classification::StaysStaged {
            declaration: None,
            ..
        }
    ));
    assert!(verdict.decision().is_none());
}

#[test]
fn ephemeral_note_is_not_published_and_durable_finding_routes_with_corpus() {
    let mut store = MemoryStore::default();
    let body = "scratch".to_string();
    submit_with_declaration(
        &mut store,
        "s-eph",
        body.clone(),
        prov(&body),
        SensitivityCeiling::Internal,
        PlacementDeclaration {
            note_class: NoteClass::EphemeralWorkingNote,
            atlas_tier: None,
        },
        "2026-12-09T00:00:00Z",
    )
    .unwrap();
    let eph = classify(
        store.submission("s-eph").unwrap(),
        &RoutingContext::default(),
    );
    assert!(matches!(eph, Classification::NotPublished { .. }));

    let finding = "durable finding".to_string();
    submit_with_declaration(
        &mut store,
        "s-find",
        finding.clone(),
        prov(&finding),
        SensitivityCeiling::Shareable,
        PlacementDeclaration {
            note_class: NoteClass::DurableFinding,
            atlas_tier: None,
        },
        "2026-12-09T00:00:00Z",
    )
    .unwrap();
    let ctx = RoutingContext {
        zettel_corpus: Some("zettel-main".to_string()),
        requested_tier: Some(SensitivityTier::Public),
        ..RoutingContext::default()
    };
    let routed = classify(store.submission("s-find").unwrap(), &ctx);
    let decision = routed.decision().expect("should route to zettel corpus");
    assert_eq!(decision.destination, "zettel-main");
    assert_eq!(decision.sensitivity, SensitivityTier::Public);
}

#[test]
fn id_native_note_routes_to_id_graph_when_all_eligibility_conditions_hold() {
    let mut store = MemoryStore::default();
    let body = "graph object".to_string();
    submit_with_declaration(
        &mut store,
        "s-id",
        body.clone(),
        prov(&body),
        SensitivityCeiling::Internal,
        PlacementDeclaration {
            note_class: NoteClass::IdNativeNote,
            atlas_tier: None,
        },
        "2026-12-09T00:00:00Z",
    )
    .unwrap();
    let ctx = RoutingContext {
        requested_tier: Some(SensitivityTier::Internal),
        id_native: Some(IdNativeEligibility {
            cited_across_systems: true,
            stable_identity: true,
            writer_set: Some("writers:core".to_string()),
            object_id: Some("obj:10192".to_string()),
        }),
        ..RoutingContext::default()
    };
    let verdict = classify(store.submission("s-id").unwrap(), &ctx);
    let decision = verdict.decision().expect("eligible id-native routes");
    assert_eq!(decision.destination, ID_GRAPH_DESTINATION);
    assert_eq!(decision.canonical_identity, "obj:10192");
}
