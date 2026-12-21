use note_submission::{
    AtlasTier, MemoryStore, NoteClass, PipelineError, PlacementDeclaration, PlacementHome,
    Provenance, ProvenanceSpan, SensitivityCeiling, SubmissionState, SubmissionStore,
    content_sha256, submit, submit_with_declaration,
};

fn valid_provenance(content: &str) -> Provenance {
    Provenance {
        source_system: "agent-session".to_string(),
        machine: "workstation-1".to_string(),
        captured_at: "2026-12-09T00:00:00Z".to_string(),
        author: "drew".to_string(),
        owner: "drew".to_string(),
        spans: vec![ProvenanceSpan {
            source: "notes/draft.md".to_string(),
            byte_range: Some((0, content.len() as u64)),
            content_sha256: content_sha256(content),
        }],
    }
}

#[test]
fn note_class_decision_table_maps_homes_and_tiers() {
    assert_eq!(
        NoteClass::DurableFinding.default_home(),
        PlacementHome::Zettel
    );
    assert_eq!(NoteClass::DurableFinding.default_tier(), AtlasTier::Tier1);
    assert_eq!(
        NoteClass::DesignRecord.default_home(),
        PlacementHome::RepoDoc
    );
    assert_eq!(NoteClass::DesignRecord.default_tier(), AtlasTier::Tier2);
    assert_eq!(
        NoteClass::IdNativeNote.default_home(),
        PlacementHome::IdGraph
    );
    assert_eq!(NoteClass::IdNativeNote.default_tier(), AtlasTier::Tier0);
    assert_eq!(
        NoteClass::EphemeralWorkingNote.default_tier(),
        AtlasTier::NotIngested
    );
}

#[test]
fn submit_records_sha256_and_rejects_duplicates_and_bad_spans() {
    let mut store = MemoryStore::default();
    let body = "verified note body".to_string();
    submit(
        &mut store,
        "sub-1",
        body.clone(),
        valid_provenance(&body),
        SensitivityCeiling::Internal,
        "2026-12-09T00:00:00Z",
    )
    .expect("first submit succeeds");

    let saved = store.submission("sub-1").expect("stored submission");
    assert_eq!(saved.state, SubmissionState::Submitted);
    assert_eq!(saved.content_sha256, content_sha256(&body));
    assert_eq!(saved.effective_declaration(), None);

    let dup = submit(
        &mut store,
        "sub-1",
        body.clone(),
        valid_provenance(&body),
        SensitivityCeiling::Internal,
        "2026-12-09T00:00:00Z",
    );
    assert!(matches!(dup, Err(PipelineError::DuplicateSubmission(_))));

    let mut bad_prov = valid_provenance(&body);
    bad_prov.spans[0].byte_range = Some((10, 2));
    let invalid = submit(
        &mut store,
        "sub-2",
        body,
        bad_prov,
        SensitivityCeiling::Internal,
        "2026-12-09T00:00:00Z",
    );
    assert!(matches!(invalid, Err(PipelineError::InvalidEnvelope(_))));
}

#[test]
fn submit_with_declaration_applies_default_tier_and_override() {
    let mut store = MemoryStore::default();
    let body = "design note".to_string();
    submit_with_declaration(
        &mut store,
        "sub-decl",
        body.clone(),
        valid_provenance(&body),
        SensitivityCeiling::Shareable,
        PlacementDeclaration {
            note_class: NoteClass::DesignRecord,
            atlas_tier: None,
        },
        "2026-12-09T00:00:00Z",
    )
    .expect("declared submit succeeds");

    let eff = store
        .submission("sub-decl")
        .unwrap()
        .effective_declaration()
        .expect("effective declaration");
    assert_eq!(eff.home, PlacementHome::RepoDoc);
    assert_eq!(eff.atlas_tier, AtlasTier::Tier2);
    assert!(eff.tier_was_defaulted);
}
