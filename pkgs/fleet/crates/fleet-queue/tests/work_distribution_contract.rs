use std::cmp::Ordering;

use fleet_queue::work::distribution::{
    ORDER_COMPARATOR_REF, OrderedItem, PartialOrder, PartialReason, SELECTION_ORDER_SCHEMA_VERSION,
    SelectionOrderInput, cmp_work_id, sort_by_canonical_identity,
};

#[test]
fn distribution_constants_are_pinned() {
    assert_eq!(SELECTION_ORDER_SCHEMA_VERSION, "fleet.selection-order/v1");
    assert_eq!(ORDER_COMPARATOR_REF, "PRI-CMP-01/tuple-1");
}

#[test]
fn cmp_work_id_orders_numeric_ids_numerically() {
    assert_eq!(cmp_work_id("9", "10"), Ordering::Less);
    assert_eq!(cmp_work_id("42", "42"), Ordering::Equal);
    assert_eq!(cmp_work_id("100", "20"), Ordering::Greater);
}

#[test]
fn sort_by_canonical_identity_orders_by_authority_then_work_id() {
    let mut items = vec![
        OrderedItem {
            authority_id: "b".to_string(),
            work_id: "1".to_string(),
            effective_urgency: 50,
            peer_rank: "1".to_string(),
            created_at: "2026-01-01T00:00:00Z".to_string(),
        },
        OrderedItem {
            authority_id: "a".to_string(),
            work_id: "10".to_string(),
            effective_urgency: 10,
            peer_rank: "2".to_string(),
            created_at: "2026-01-01T00:00:00Z".to_string(),
        },
        OrderedItem {
            authority_id: "a".to_string(),
            work_id: "2".to_string(),
            effective_urgency: 90,
            peer_rank: "3".to_string(),
            created_at: "2026-01-01T00:00:00Z".to_string(),
        },
    ];
    sort_by_canonical_identity(&mut items);
    let keys: Vec<(&str, &str)> = items
        .iter()
        .map(|i| (i.authority_id.as_str(), i.work_id.as_str()))
        .collect();
    assert_eq!(keys, vec![("a", "2"), ("a", "10"), ("b", "1")]);
}

#[test]
fn partial_order_is_refused_with_stable_reason_codes() {
    for reason in [
        PartialReason::Paginated,
        PartialReason::Truncated,
        PartialReason::UnknownCompleteness,
    ] {
        assert!(!reason.code().is_empty());
        assert!(!reason.detail().is_empty());
        let res = SelectionOrderInput::from_partial(PartialOrder {
            items: Vec::new(),
            reason,
        });
        assert!(res.is_err());
    }
}
