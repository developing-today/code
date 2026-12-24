#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use id_worlds::host::{HostFile, WorldRecord};
use id_worlds::world::{
    Coordinator, ExportReceipt, ImportReceipt, ReconcileOutcome, STUCK_THRESHOLD_MS, TransitStage,
};

fn world_with_jurisdiction(jurisdiction: &str) -> WorldRecord {
    let mut host = HostFile::empty(Path::new("/srv/id-worlds"));
    host.worlds.insert("arena".to_owned(), WorldRecord::default());
    host.bind_jurisdiction("arena", jurisdiction).unwrap();
    host.worlds.remove("arena").unwrap()
}

#[test]
fn coordinator_reconciles_missing_and_present_receipts_and_flags_stuck() {
    assert_eq!(STUCK_THRESHOLD_MS, 60_000);
    let world = world_with_jurisdiction("eu-central");
    let mut coord = Coordinator::new_for_world(&world, "eu-central", 1).unwrap();
    assert_eq!(coord.world_jurisdiction(), Some("eu-central"));

    coord
        .register_owner_in_jurisdiction("ent-r", "eu-1", 1, Some("eu-central"))
        .unwrap();
    coord
        .start_handoff_in_jurisdiction(
            "hf-r",
            "ent-r",
            "eu-2",
            Some("eu-central"),
            "mod-1",
            "schema-1",
            1_000,
        )
        .unwrap();

    let active = coord.active_handoff("ent-r").unwrap();
    assert!(!active.is_stuck(1_000 + STUCK_THRESHOLD_MS - 1));
    assert!(active.is_stuck(1_000 + STUCK_THRESHOLD_MS));

    let status = coord.in_transit_status("ent-r", 1_000 + STUCK_THRESHOLD_MS).unwrap();
    assert_eq!(status.stage, TransitStage::Stuck);

    assert_eq!(
        coord.reconcile("hf-r", None, None, 2_000).unwrap(),
        ReconcileOutcome::AwaitingExport
    );

    let exp = ExportReceipt {
        handoff_id: "hf-r".to_owned(),
        entity_ref: "ent-r".to_owned(),
        source_region: "eu-1".to_owned(),
        target_region: "eu-2".to_owned(),
        destination_jurisdiction: Some("eu-central".to_owned()),
        prior_owner_epoch: 1,
        program_module_hash: "mod-1".to_owned(),
        payload_schema: "schema-1".to_owned(),
        payload_digest: "dig-1".to_owned(),
    };
    let imp = ImportReceipt {
        handoff_id: "hf-r".to_owned(),
        entity_ref: "ent-r".to_owned(),
        source_region: "eu-1".to_owned(),
        target_region: "eu-2".to_owned(),
        destination_jurisdiction: Some("eu-central".to_owned()),
        prior_owner_epoch: 1,
        new_owner_epoch: 2,
        program_module_hash: "mod-1".to_owned(),
        payload_schema: "schema-1".to_owned(),
        payload_digest: "dig-1".to_owned(),
    };
    assert!(matches!(
        coord.reconcile("hf-r", Some(&exp), Some(&imp), 2_500).unwrap(),
        ReconcileOutcome::Completed(_)
    ));
}
