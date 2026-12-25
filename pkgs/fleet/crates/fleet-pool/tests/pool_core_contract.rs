use fleet_pool::{DEFAULT_INFERRED_WALL_TTL, Member, NodeId};

#[test]
fn pool_wall_ttl_and_node_id_member_contract() {
    assert_eq!(DEFAULT_INFERRED_WALL_TTL, 300);

    let a = NodeId::new("provider-a/model-1");
    let b = NodeId::from("provider-a/model-1");
    let c = NodeId::from("provider-b/model-1");

    assert_eq!(a, b);
    assert!(a < c);
    assert_eq!(a.as_str(), "provider-a/model-1");
    assert_eq!(a.to_string(), "provider-a/model-1");
    assert_eq!(Member::id(&a), "provider-a/model-1");

    let owned = String::from("provider-c/model-2");
    assert_eq!(Member::id(&owned), "provider-c/model-2");
}
