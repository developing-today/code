#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::world_intent::{
    Blending, Channel, EntityConfig, INTENT_VERSION, IntentDoc, IntentResolver, IntentSource,
    OnMissing, Superseded,
};
use serde_json::json;

#[test]
fn intent_resolver_blends_channels_and_roundtrips_checkpoint() {
    let mut resolver = IntentResolver::new(1);
    resolver.configure(
        "hero",
        EntityConfig {
            owner: "alice".to_owned(),
            blending: Blending::HumanWins,
            on_missing: OnMissing::Repeat,
        },
    );

    resolver
        .submit_doc(
            Channel::Function,
            "alice",
            IntentDoc {
                intent_version: INTENT_VERSION,
                tick: 1,
                entity: "hero".to_owned(),
                action: json!({ "move": "west" }),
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
                action: json!({ "move": "east" }),
                expires_tick: 1,
            },
        )
        .unwrap();

    let tick1 = resolver.close();
    assert_eq!(tick1.tick_id, 1);
    assert_eq!(tick1.effective.len(), 1);
    assert_eq!(tick1.effective[0].source, IntentSource::Human);
    assert_eq!(
        tick1.effective[0].superseded.as_ref().unwrap().source,
        Superseded::SupersededByHuman
    );

    let cp = resolver.checkpoint();
    let mut restored = IntentResolver::from_checkpoint(cp).unwrap();
    assert_eq!(restored.open_tick(), 2);

    let tick2 = restored.close();
    assert_eq!(tick2.effective[0].source, IntentSource::FallbackRepeat);
    assert_eq!(tick2.effective[0].action, Some(json!({ "move": "east" })));
}
