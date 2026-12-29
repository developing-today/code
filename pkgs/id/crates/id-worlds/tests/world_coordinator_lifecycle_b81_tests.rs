#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::{
    Coordinator, CoordinatorError, ExportReceipt, HandoffStage, ImportReceipt, ObserveOutcome,
};

#[test]
fn coordinator_completes_full_handoff_lifecycle() {
    let mut coord = Coordinator::new(1);
    coord.register_owner("ent-1", "us-east", 1).unwrap();
    assert_eq!(coord.owner_of("ent-1").unwrap().region, "us-east");
    assert_eq!(coord.tracked_entities().len(), 1);

    coord
        .start_handoff("hf-1", "ent-1", "us-west", "mod-hash", "schema-v1", 1000)
        .unwrap();
    assert_eq!(
        coord.active_handoff("ent-1").unwrap().stage,
        HandoffStage::Started
    );

    let exp = ExportReceipt {
        handoff_id: "hf-1".to_owned(),
        entity_ref: "ent-1".to_owned(),
        source_region: "us-east".to_owned(),
        target_region: "us-west".to_owned(),
        destination_jurisdiction: None,
        prior_owner_epoch: 1,
        program_module_hash: "mod-hash".to_owned(),
        payload_schema: "schema-v1".to_owned(),
        payload_digest: "digest-abc".to_owned(),
    };
    assert_eq!(
        coord.observe_export(&exp, 1100).unwrap(),
        ObserveOutcome::Appended
    );
    assert_eq!(
        coord.observe_export(&exp, 1101).unwrap(),
        ObserveOutcome::AlreadyRecorded
    );

    let imp = ImportReceipt {
        handoff_id: "hf-1".to_owned(),
        entity_ref: "ent-1".to_owned(),
        source_region: "us-east".to_owned(),
        target_region: "us-west".to_owned(),
        destination_jurisdiction: None,
        prior_owner_epoch: 1,
        new_owner_epoch: 2,
        program_module_hash: "mod-hash".to_owned(),
        payload_schema: "schema-v1".to_owned(),
        payload_digest: "digest-abc".to_owned(),
    };
    assert_eq!(
        coord.observe_import(&imp, 1200).unwrap(),
        ObserveOutcome::Appended
    );
    let completion = coord.complete("hf-1").unwrap();
    assert_eq!(completion.new_owner_epoch, 2);
    assert_eq!(coord.owner_of("ent-1").unwrap().region, "us-west");
    assert!(coord.active_handoff("ent-1").is_none());
}

#[test]
fn coordinator_cancel_blocks_once_export_exists() {
    let mut coord = Coordinator::new(1);
    coord.register_owner("ent-2", "us-east", 1).unwrap();
    coord
        .start_handoff("hf-2", "ent-2", "us-west", "mod-hash", "schema-v1", 1000)
        .unwrap();
    assert!(matches!(
        coord.cancel("hf-2", "abort", true),
        Err(CoordinatorError::ExportAlreadyCommitted)
    ));
    coord.cancel("hf-2", "abort", false).unwrap();
    assert!(coord.active_handoff("ent-2").is_none());
}
