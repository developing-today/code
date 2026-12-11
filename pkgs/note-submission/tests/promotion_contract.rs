use note_submission::{
    content_sha256, promote, stage, submit, CorpusControl, DestinationWriter, HumanApproval,
    MemoryStore, NoteOutStatus, PipelineError, PlacementDecision, Provenance, ProvenanceSpan,
    SensitivityCeiling, SensitivityTier, SubmissionState, SubmissionStore, UploadAttemptStatus,
};

#[derive(Default)]
struct RecordingWriter {
    published: Vec<(String, String, String)>,
}

impl DestinationWriter for RecordingWriter {
    fn publish(
        &mut self,
        destination: &str,
        canonical_identity: &str,
        content: &str,
    ) -> Result<(), String> {
        self.published.push((
            destination.to_string(),
            canonical_identity.to_string(),
            content.to_string(),
        ));
        Ok(())
    }
}

fn setup_staged(store: &mut MemoryStore, id: &str, body: &str) {
    let prov = Provenance {
        source_system: "agent".to_string(),
        machine: "host".to_string(),
        captured_at: "2026-12-09T00:00:00Z".to_string(),
        author: "drew".to_string(),
        owner: "drew".to_string(),
        spans: vec![ProvenanceSpan {
            source: "note.md".to_string(),
            byte_range: None,
            content_sha256: content_sha256(body),
        }],
    };
    submit(
        store,
        id,
        body.to_string(),
        prov,
        SensitivityCeiling::Internal,
        "2026-12-09T00:00:00Z",
    )
    .unwrap();
    stage(
        store,
        id,
        PlacementDecision {
            destination: "zettel-internal".to_string(),
            canonical_identity: format!("note:{id}"),
            source_revision: "rev-1".to_string(),
            sensitivity: SensitivityTier::Internal,
            rationale: "internal note".to_string(),
        },
        "2026-12-09T00:01:00Z",
    )
    .unwrap();
}

#[test]
fn promote_fails_closed_without_control_and_succeeds_when_enabled() {
    let mut store = MemoryStore::default();
    let mut writer = RecordingWriter::default();
    setup_staged(&mut store, "p-1", "hello promotion");

    let approval = HumanApproval {
        human_id: "drew".to_string(),
        approved_destination: "zettel-internal".to_string(),
        approved_sensitivity: SensitivityTier::Internal,
        rationale: "approved".to_string(),
        approved_at: "2026-12-09T00:02:00Z".to_string(),
    };

    let missing = promote(&mut store, &mut writer, "p-1", &approval);
    assert!(matches!(missing, Err(PipelineError::ControlUnavailable(_))));
    assert!(writer.published.is_empty());
    assert_eq!(store.upload_attempts.len(), 1);
    assert_eq!(
        store.upload_attempts[0].status,
        UploadAttemptStatus::HeldByControl
    );

    store.corpus_controls.insert(
        "zettel-internal".to_string(),
        CorpusControl {
            destination: "zettel-internal".to_string(),
            enabled: true,
            manual_hold: true,
            updated_at: "2026-12-09T00:02:30Z".to_string(),
        },
    );
    let held = promote(&mut store, &mut writer, "p-1", &approval);
    assert!(matches!(held, Err(PipelineError::ControlHeld(_))));
    assert!(writer.published.is_empty());

    store
        .corpus_controls
        .get_mut("zettel-internal")
        .unwrap()
        .manual_hold = false;
    promote(&mut store, &mut writer, "p-1", &approval).expect("promotion succeeds");
    assert_eq!(writer.published.len(), 1);
    assert_eq!(store.notes_out.len(), 1);
    assert_eq!(store.notes_out[0].status, NoteOutStatus::Published);
    assert_eq!(
        store.submission("p-1").unwrap().state,
        SubmissionState::Promoted
    );
    assert!(store.staged("p-1").is_none());
}
