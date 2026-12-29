//! Contract and edge-case tests for `id_bevy_bridge::schema` fail-closed
//! classification, rule replacement, and deterministic `world_predicates` order.

use id_bevy_bridge::{BridgeSchema, ComponentRule, DataClass, PredicateRule};

#[test]
fn unclassified_predicates_fail_closed_by_default() {
    let schema = BridgeSchema::new();
    assert!(schema.is_empty());
    assert_eq!(schema.len(), 0);
    assert_eq!(schema.rule("world.position"), None);
    assert!(!schema.contains("world.position"));
    assert!(!schema.is_world_predicate("world.position"));
    assert!(schema.world_predicates().is_empty());
}

#[test]
fn data_class_projection_flag_and_world_predicate_sorting() {
    assert!(DataClass::World.is_projected());
    assert!(!DataClass::Presentation.is_projected());
    assert!(!DataClass::Local.is_projected());

    let mut schema = BridgeSchema::new();
    schema.register(
        "z_pos",
        PredicateRule {
            class: DataClass::World,
            component: ComponentRule::Position2,
        },
    );
    schema.register(
        "m_local",
        PredicateRule {
            class: DataClass::Local,
            component: ComponentRule::Name,
        },
    );
    schema.register(
        "a_name",
        PredicateRule {
            class: DataClass::World,
            component: ComponentRule::Name,
        },
    );
    schema.register(
        "b_ui",
        PredicateRule {
            class: DataClass::Presentation,
            component: ComponentRule::Name,
        },
    );

    assert_eq!(schema.len(), 4);
    assert!(schema.is_world_predicate("a_name"));
    assert!(schema.is_world_predicate("z_pos"));
    assert!(!schema.is_world_predicate("b_ui"));
    assert!(!schema.is_world_predicate("m_local"));
    assert_eq!(schema.world_predicates(), vec!["a_name", "z_pos"]);
}

#[test]
fn re_registering_predicate_replaces_rule_and_updates_projection_set() {
    let mut schema = BridgeSchema::new();
    let world_rule = PredicateRule {
        class: DataClass::World,
        component: ComponentRule::Name,
    };
    let presentation_rule = PredicateRule {
        class: DataClass::Presentation,
        component: ComponentRule::Name,
    };

    schema.register("avatar.label", world_rule);
    assert_eq!(schema.rule("avatar.label"), Some(world_rule));
    assert!(schema.is_world_predicate("avatar.label"));

    schema.register("avatar.label", presentation_rule);
    assert_eq!(schema.len(), 1);
    assert_eq!(schema.rule("avatar.label"), Some(presentation_rule));
    assert!(!schema.is_world_predicate("avatar.label"));
    assert!(schema.world_predicates().is_empty());
}
