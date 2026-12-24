use fleet_pool::model_route::{ModelRoute, RouteLeg, RouteOutcome};

#[test]
fn route_leg_node_id_and_quota_wall_skip_contract() {
    let leg1 = RouteLeg::new("acme", "fast");
    let leg2 = RouteLeg::new("beta", "steady");
    assert_eq!(leg1.node_id().as_str(), "acme/fast");

    let mut route = ModelRoute::new("default", vec![leg1.clone(), leg2.clone()], &[]);
    assert_eq!(route.select(10), Some(leg1.clone()));

    route.record(
        &leg1,
        &RouteOutcome::Quota {
            reset_hint: None,
            evidence: "429 quota exhausted".to_string(),
        },
        10,
    );

    assert_eq!(route.select(11), Some(leg2));
}
