#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_notion::reimport::{ChangeKind, plan_reimport};
use id_import_notion::{Inventory, InventoryObject};
use serde_json::json;

fn page_obj(id: &str, edited: &str) -> InventoryObject {
    InventoryObject {
        id: id.to_owned(),
        kind: "page".to_owned(),
        parent_id: None,
        source: json!({"id": id, "last_edited_time": edited}),
    }
}

#[test]
fn plan_reimport_identical_inventories_is_noop() {
    let mut inv = Inventory::default();
    inv.objects
        .insert("p-1".to_owned(), page_obj("p-1", "2026-01-01T00:00:00Z"));
    let plan = plan_reimport(&inv, &inv).unwrap();
    assert!(plan.is_noop());
    assert!(plan.import_ids().is_empty());
    assert_eq!(plan.changes.len(), 1);
    assert_eq!(plan.changes[0].kind, ChangeKind::Unchanged);
}

#[test]
fn plan_reimport_classifies_new_changed_and_missing() {
    let mut prev = Inventory::default();
    prev.objects.insert(
        "p-keep".to_owned(),
        page_obj("p-keep", "2026-01-01T00:00:00Z"),
    );
    prev.objects.insert(
        "p-gone".to_owned(),
        page_obj("p-gone", "2026-01-01T00:00:00Z"),
    );

    let mut curr = Inventory::default();
    curr.objects.insert(
        "p-keep".to_owned(),
        page_obj("p-keep", "2026-02-01T00:00:00Z"),
    );
    curr.objects.insert(
        "p-new".to_owned(),
        page_obj("p-new", "2026-02-01T00:00:00Z"),
    );

    let plan = plan_reimport(&prev, &curr).unwrap();
    assert!(!plan.is_noop());
    assert_eq!(
        plan.import_ids(),
        vec!["p-keep".to_owned(), "p-new".to_owned()]
    );
    let gone = plan
        .changes
        .iter()
        .find(|c| c.object_id == "p-gone")
        .unwrap();
    assert_eq!(gone.kind, ChangeKind::MissingFromSource);
}
