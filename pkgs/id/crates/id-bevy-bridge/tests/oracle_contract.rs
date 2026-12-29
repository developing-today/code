#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use bevy_ecs::world::World;
use id_bevy_bridge::fixture::{HostedWorldFixture, JournalDelta};
use id_bevy_bridge::oracle::{canonical_state, check_replay, compare, replay};
use id_bevy_bridge::projection::apply_position;
use id_bevy_bridge::schema::{BridgeSchema, ComponentRule, DataClass, PredicateRule};
use serde_json::json;

#[test]
fn replay_oracle_confirms_live_world_matches_journal_replay() {
    let mut schema = BridgeSchema::new();
    schema.register(
        "world:name",
        PredicateRule {
            class: DataClass::World,
            component: ComponentRule::Name,
        },
    );

    let fixture = HostedWorldFixture::new();
    fixture.append(vec![JournalDelta::Upsert {
        position: 1,
        id: "item-1".to_owned(),
        values: vec![("world:name".to_owned(), json!("Compass"))],
    }]);

    let journal = fixture.journal();
    let mut live = World::new();
    for batch in &journal {
        apply_position(&mut live, &schema, batch.position, &batch.deltas).unwrap();
    }

    let live_state = canonical_state(&mut live);
    let replayed = replay(&schema, &journal, Some(1)).unwrap();
    compare(&live_state, &replayed).unwrap();
    check_replay(&mut live, &schema, &journal).unwrap();
}
