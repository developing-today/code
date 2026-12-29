#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world_intent::{
    Blending, Channel, EntityConfig, INTENT_VERSION, IntentDoc, IntentRefusal, IntentResolver,
    IntentSource, OnMissing, Superseded,
};

#[test]
fn blends_human_and_function_intents_and_round_trips_checkpoint() {
    let mut resolver = IntentResolver::new(1);
    assert_eq!(resolver.open_tick(), 1);
    resolver.configure(
        "hero",
        EntityConfig {
            owner: "alice".to_owned(),
            blending: Blending::HumanWins,
            on_missing: OnMissing::Repeat,
        },
    );

    // Non-owner submission is refused.
    let bad = resolver.submit_doc(
        Channel::Human,
        "mallory",
        IntentDoc {
            intent_version: INTENT_VERSION,
            tick: 1,
            entity: "hero".to_owned(),
            action: serde_json::json!({"move": "north"}),
            expires_tick: 1,
        },
    );
    assert_eq!(bad, Err(IntentRefusal::EntityNotOwned));

    // Both function and human submit for tick 1; HumanWins supersedes function.
    resolver
        .submit_doc(
            Channel::Function,
            "alice",
            IntentDoc {
                intent_version: INTENT_VERSION,
                tick: 1,
                entity: "hero".to_owned(),
                action: serde_json::json!({"move": "east"}),
                expires_tick: 1,
            },
        )
        .unwrap();
    resolver
        .submit_doc(
            Channel::Human,
            "alice",
            IntentDoc {
                intent_version: INTENT_VERSION,
                tick: 1,
                entity: "hero".to_owned(),
                action: serde_json::json!({"move": "west"}),
                expires_tick: 1,
            },
        )
        .unwrap();

    let cp = resolver.checkpoint();
    let mut restored = IntentResolver::from_checkpoint(cp).unwrap();
    let tick1 = restored.close();
    assert_eq!(tick1.tick_id, 1);
    assert_eq!(tick1.effective.len(), 1);
    assert_eq!(tick1.effective[0].source, IntentSource::Human);
    assert_eq!(
        tick1.effective[0].superseded.as_ref().unwrap().source,
        Superseded::SupersededByHuman
    );

    // Tick 2 with no submissions falls back to Repeat.
    let tick2 = restored.close();
    assert_eq!(tick2.tick_id, 2);
    assert_eq!(tick2.effective[0].source, IntentSource::FallbackRepeat);
    assert_eq!(
        restored.last_action("hero"),
        Some(&serde_json::json!({"move": "west"}))
    );
}
