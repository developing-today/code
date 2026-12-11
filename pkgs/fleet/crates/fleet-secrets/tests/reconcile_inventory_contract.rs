use fleet_secrets::reconcile::inventory::{
    Completeness, InventoryAssembly, InventoryEntry, InventoryPage, LogicalId, NativeBinding,
    NativeId, Revision, ScopeEpoch, ScopeId,
};

fn entry(id: &str) -> InventoryEntry {
    InventoryEntry {
        logical_id: LogicalId::new(id),
        binding: NativeBinding::new(NativeId::new(format!("nat-{id}")), Revision::new("rev-1")),
        field_catalog_digest: "d".repeat(64),
    }
}

#[test]
fn inventory_assembly_tracks_empty_partial_and_complete_pages() {
    let mut inv = InventoryAssembly::new(ScopeId::new("scope-inv"), ScopeEpoch(1));
    assert_eq!(inv.completeness(), Completeness::Empty);
    assert!(!inv.completeness().is_complete());

    inv.add_page(InventoryPage {
        index: 0,
        entries: vec![entry("a")],
        continuation: Some("tok-1".to_string()),
    })
    .expect("add page 0");
    assert_eq!(inv.completeness(), Completeness::MissingTerminalPage);

    inv.add_page(InventoryPage {
        index: 1,
        entries: vec![entry("b")],
        continuation: None,
    })
    .expect("add terminal page 1");
    assert_eq!(inv.completeness(), Completeness::Complete);
    assert!(inv.completeness().is_complete());
    assert_eq!(inv.entries().len(), 2);
}

#[test]
fn duplicate_logical_item_breaks_completeness() {
    let mut inv = InventoryAssembly::new(ScopeId::new("scope-dup"), ScopeEpoch(2));
    inv.add_page(InventoryPage {
        index: 0,
        entries: vec![entry("dup"), entry("dup")],
        continuation: None,
    })
    .expect("add page");
    assert_eq!(
        inv.completeness(),
        Completeness::DuplicateItem {
            logical_id: LogicalId::new("dup"),
        }
    );
}
