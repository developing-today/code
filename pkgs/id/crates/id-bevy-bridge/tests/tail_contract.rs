#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use bevy_ecs::world::World;
use id_bevy_bridge::fixture::{HostedWorldFixture, JournalDelta};
use id_bevy_bridge::projection::applied_position;
use id_bevy_bridge::schema::{BridgeSchema, ComponentRule, DataClass, PredicateRule};
use id_bevy_bridge::tail::{JournalLag, JournalTail, LagBudget, tail_journal};
use serde_json::json;

#[test]
fn tail_journal_respects_lag_budget_and_updates_journal_lag() {
    let budget = LagBudget::new(1);
    assert_eq!(budget.per_tick(), 1);

    let fixture = Arc::new(HostedWorldFixture::new());
    fixture.append(vec![JournalDelta::Upsert {
        position: 1,
        id: "e1".to_owned(),
        values: vec![("world:name".to_owned(), json!("One"))],
    }]);
    fixture.append(vec![JournalDelta::Upsert {
        position: 2,
        id: "e2".to_owned(),
        values: vec![("world:name".to_owned(), json!("Two"))],
    }]);

    let mut schema = BridgeSchema::new();
    schema.register(
        "world:name",
        PredicateRule {
            class: DataClass::World,
            component: ComponentRule::Name,
        },
    );

    let mut world = World::new();
    world.insert_resource(JournalTail::new(fixture, schema, budget));

    tail_journal(&mut world);
    assert_eq!(applied_position(&world), Some(1));
    let lag1 = *world.resource::<JournalLag>();
    assert_eq!(lag1.applied_last_tick, 1);
    assert!(!lag1.caught_up());

    tail_journal(&mut world);
    assert_eq!(applied_position(&world), Some(2));
    let lag2 = *world.resource::<JournalLag>();
    assert!(lag2.caught_up());
}
