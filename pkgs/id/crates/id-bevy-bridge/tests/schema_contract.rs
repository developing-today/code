#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_bevy_bridge::schema::{BridgeSchema, ComponentRule, DataClass, PredicateRule};

#[test]
fn bridge_schema_registers_and_resolves_predicate_rules() {
    let mut schema = BridgeSchema::new();
    assert!(schema.rule("world:name").is_none());

    let name_rule = PredicateRule {
        class: DataClass::World,
        component: ComponentRule::Name,
    };
    let pos_rule = PredicateRule {
        class: DataClass::Presentation,
        component: ComponentRule::Position2,
    };

    schema.register("world:name", name_rule);
    schema.register("world:pos", pos_rule);

    assert_eq!(schema.rule("world:name"), Some(name_rule));
    assert_eq!(schema.rule("world:pos"), Some(pos_rule));
    assert_eq!(schema.rule("world:other"), None);
}
