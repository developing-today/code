//! Tick intent resolution (#5968 design, `2026-11-23T21-00-00Z_design_id_tick_intent_data_model`).
//!
//! An intent is a per-entity, per-tick desired action. It is advisory: the
//! world resolves it. [`IntentResolver`] is the world-side half of that
//! design's tick sequence (§1 steps 1–2):
//!
//! - **Collect** ([`IntentResolver::submit`]): a human client or a user
//!   function submits an [`IntentDoc`] for the open tick. A document that
//!   does not decode, names another schema version, or does not expire on
//!   the tick it names is `malformed`; one naming a closed tick is `late`;
//!   one for an entity the submitter does not own is `entity_not_owned`
//!   (§2, `world.intend`). Each `(entity, tick, channel)` has one slot: a
//!   resubmission in the window replaces it (a function that crashed
//!   mid-tick resubmits, §2).
//! - **Resolve** ([`IntentResolver::close`]): each configured entity gets
//!   exactly one effective intent. When both channels filled the slot, the
//!   entity's [`Blending`] picks one source whole and the other is logged as
//!   superseded (§4). An empty slot takes the fallback chain (§3): repeat the
//!   entity's last effective action, or stand still where the entity declares
//!   `on_missing: "hold"`. A function that timed out simply has no
//!   submission, so it falls back the same way.
//!
//! The result is the §6 replay record for the tick: every effective intent
//! with its source, so replay never needs arrival timing. Stepping the world
//! and projecting views are the world program's; this module never reads a
//! clock. With the `sandbox` feature, [`IntentResolver::submit_function_tick`]
//! feeds a [`crate::world_function_tick::FunctionTickLog`] in as the function
//! channel.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The intent schema version this resolver accepts (§3).
pub const INTENT_VERSION: u32 = 1;

/// One submitted intent (§3). It is submitted against the view of tick
/// `tick - 1` and is effective for `tick` only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntentDoc {
    /// Must be [`INTENT_VERSION`].
    pub intent_version: u32,
    /// The tick the intent is for.
    pub tick: u64,
    /// The entity it moves.
    pub entity: String,
    /// The world-defined action.
    pub action: serde_json::Value,
    /// Must equal `tick`: an intent is never carried forward implicitly.
    pub expires_tick: u64,
}

/// Why a submission was refused: the `error` of a `world.intend` answer with
/// `ok: false` (§2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntentRefusal {
    /// It names a tick whose window has closed.
    Late,
    /// It does not decode, names another schema version or a tick that is
    /// not open yet, or does not expire on its own tick.
    Malformed,
    /// The entity is not configured or the submitter does not own it.
    EntityNotOwned,
}

/// Which input path a submission came through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    /// A human client's input.
    Human,
    /// A user function's intent.
    Function,
}

/// Which channel wins when both fill an entity's slot (§4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Blending {
    /// The default: human input wins.
    #[default]
    HumanWins,
    /// A delegated entity: the function intent wins.
    DelegateWins,
}

/// What an entity does when its slot is empty (§3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnMissing {
    /// Repeat the last effective action (momentum).
    #[default]
    Repeat,
    /// Stand still (turrets, cursors).
    Hold,
}

/// One entity's world configuration (§3, §4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityConfig {
    /// The user whose human input and functions may move it.
    pub owner: String,
    /// Which channel wins a shared tick.
    #[serde(default)]
    pub blending: Blending,
    /// The fallback for an empty slot.
    #[serde(default)]
    pub on_missing: OnMissing,
}

/// Where an effective intent came from (§3, §4); the replay log's `source`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IntentSource {
    /// A human input.
    #[serde(rename = "human")]
    Human,
    /// A function intent.
    #[serde(rename = "function")]
    Function,
    /// The entity's last effective action, repeated.
    #[serde(rename = "fallback:repeat")]
    FallbackRepeat,
    /// Standing still, by the entity's `on_missing: "hold"`.
    #[serde(rename = "fallback:hold")]
    FallbackHold,
    /// Nothing to repeat yet: no action.
    #[serde(rename = "fallback:none")]
    FallbackNone,
}

/// Why a submitted intent did not take effect (§4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Superseded {
    /// A function intent the human input beat.
    SupersededByHuman,
    /// A human input the delegate's function intent beat.
    SupersededByDelegate,
}

/// A submitted intent that lost its slot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupersededIntent {
    /// Its action.
    pub action: serde_json::Value,
    /// Why it lost.
    pub source: Superseded,
}

/// One entity's effective intent for a tick.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectiveIntent {
    /// The entity.
    pub entity: String,
    /// The action the world steps with; `None` is no action.
    pub action: Option<serde_json::Value>,
    /// Where it came from.
    pub source: IntentSource,
    /// The other channel's intent, when it lost the slot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded: Option<SupersededIntent>,
}

/// The intents half of a tick's replay record (§6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentTick {
    /// The tick.
    pub tick_id: u64,
    /// The intent schema version.
    pub intent_version: u32,
    /// One effective intent per configured entity, in entity order.
    pub effective: Vec<EffectiveIntent>,
}

/// Collects intents for the open tick and resolves them (§1 steps 1–2).
#[derive(Clone, Debug)]
pub struct IntentResolver {
    entities: BTreeMap<String, EntityConfig>,
    open: u64,
    slots: BTreeMap<(String, Channel), serde_json::Value>,
    last: BTreeMap<String, serde_json::Value>,
}

/// Host-private resolver state needed to continue mapped intents after a
/// durable world actor restart. This checkpoint is stored outside the public
/// world journal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntentResolverCheckpoint {
    entities: BTreeMap<String, EntityConfig>,
    open: u64,
    slots: Vec<IntentResolverSlotCheckpoint>,
    last: BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct IntentResolverSlotCheckpoint {
    entity: String,
    channel: Channel,
    action: serde_json::Value,
}

/// A malformed host-private resolver checkpoint.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum IntentResolverCheckpointError {
    /// A slot names an entity absent from the resolver configuration.
    #[error("intent resolver checkpoint slot names unknown entity {entity:?}")]
    UnknownSlotEntity { entity: String },
    /// A checkpoint repeats a slot for one entity/channel pair.
    #[error("intent resolver checkpoint repeats {entity:?}/{channel:?}")]
    DuplicateSlot { entity: String, channel: Channel },
    /// A remembered action names an entity absent from the resolver configuration.
    #[error("intent resolver checkpoint remembers unknown entity {entity:?}")]
    UnknownLastEntity { entity: String },
}

impl IntentResolver {
    /// A resolver whose first open tick is `open`.
    pub const fn new(open: u64) -> Self {
        Self {
            entities: BTreeMap::new(),
            open,
            slots: BTreeMap::new(),
            last: BTreeMap::new(),
        }
    }

    /// Capture host-private resolver state for durable world storage.
    #[must_use]
    pub fn checkpoint(&self) -> IntentResolverCheckpoint {
        IntentResolverCheckpoint {
            entities: self.entities.clone(),
            open: self.open,
            slots: self
                .slots
                .iter()
                .map(|((entity, channel), action)| IntentResolverSlotCheckpoint {
                    entity: entity.clone(),
                    channel: *channel,
                    action: action.clone(),
                })
                .collect(),
            last: self.last.clone(),
        }
    }

    /// Restore host-private resolver state, refusing inconsistent slots and
    /// remembered actions rather than silently dropping them.
    pub fn from_checkpoint(
        checkpoint: IntentResolverCheckpoint,
    ) -> Result<Self, IntentResolverCheckpointError> {
        let mut slots = BTreeMap::new();
        for slot in checkpoint.slots {
            if !checkpoint.entities.contains_key(&slot.entity) {
                return Err(IntentResolverCheckpointError::UnknownSlotEntity {
                    entity: slot.entity,
                });
            }
            let key = (slot.entity.clone(), slot.channel);
            if slots.insert(key, slot.action).is_some() {
                return Err(IntentResolverCheckpointError::DuplicateSlot {
                    entity: slot.entity,
                    channel: slot.channel,
                });
            }
        }
        if let Some(entity) = checkpoint
            .last
            .keys()
            .find(|entity| !checkpoint.entities.contains_key(*entity))
        {
            return Err(IntentResolverCheckpointError::UnknownLastEntity {
                entity: entity.clone(),
            });
        }
        Ok(Self {
            entities: checkpoint.entities,
            open: checkpoint.open,
            slots,
            last: checkpoint.last,
        })
    }

    /// Configure (or reconfigure) an entity.
    pub fn configure(&mut self, entity: impl Into<String>, config: EntityConfig) {
        self.entities.insert(entity.into(), config);
    }

    /// Remove an entity, its pending slots and its last action.
    pub fn remove(&mut self, entity: &str) {
        self.entities.remove(entity);
        self.slots.retain(|(slot, _), _| slot != entity);
        self.last.remove(entity);
    }

    /// The tick whose window is open.
    pub const fn open_tick(&self) -> u64 {
        self.open
    }

    /// The entity's last effective action, if any.
    pub fn last_action(&self, entity: &str) -> Option<&serde_json::Value> {
        self.last.get(entity)
    }

    /// Submit an encoded [`IntentDoc`] from `submitter` through `channel`.
    pub fn submit(
        &mut self,
        channel: Channel,
        submitter: &str,
        document: &[u8],
    ) -> Result<(), IntentRefusal> {
        let doc: IntentDoc =
            serde_json::from_slice(document).map_err(|_undecodable| IntentRefusal::Malformed)?;
        self.submit_doc(channel, submitter, doc)
    }

    /// Submit a decoded [`IntentDoc`] from `submitter` through `channel`.
    pub fn submit_doc(
        &mut self,
        channel: Channel,
        submitter: &str,
        doc: IntentDoc,
    ) -> Result<(), IntentRefusal> {
        if doc.intent_version != INTENT_VERSION || doc.expires_tick != doc.tick {
            return Err(IntentRefusal::Malformed);
        }
        if doc.tick < self.open {
            return Err(IntentRefusal::Late);
        }
        if doc.tick > self.open {
            return Err(IntentRefusal::Malformed);
        }
        match self.entities.get(&doc.entity) {
            Some(config) if config.owner == submitter => {}
            _ => return Err(IntentRefusal::EntityNotOwned),
        }
        self.slots.insert((doc.entity, channel), doc.action);
        Ok(())
    }

    /// Close the open tick: resolve one effective intent per configured
    /// entity, remember the effective actions, and open the next tick.
    pub fn close(&mut self) -> IntentTick {
        let mut slots = std::mem::take(&mut self.slots);
        let mut effective = Vec::with_capacity(self.entities.len());
        for (entity, config) in &self.entities {
            let human = slots.remove(&(entity.clone(), Channel::Human));
            let function = slots.remove(&(entity.clone(), Channel::Function));
            let resolved = match (human, function, config.blending) {
                (Some(human), Some(function), Blending::HumanWins) => EffectiveIntent {
                    entity: entity.clone(),
                    action: Some(human),
                    source: IntentSource::Human,
                    superseded: Some(SupersededIntent {
                        action: function,
                        source: Superseded::SupersededByHuman,
                    }),
                },
                (Some(human), Some(function), Blending::DelegateWins) => EffectiveIntent {
                    entity: entity.clone(),
                    action: Some(function),
                    source: IntentSource::Function,
                    superseded: Some(SupersededIntent {
                        action: human,
                        source: Superseded::SupersededByDelegate,
                    }),
                },
                (Some(human), None, _) => submitted(entity, human, IntentSource::Human),
                (None, Some(function), _) => submitted(entity, function, IntentSource::Function),
                (None, None, _) => self.fallback(entity, config.on_missing),
            };
            if let (Some(action), IntentSource::Human | IntentSource::Function) =
                (&resolved.action, resolved.source)
            {
                self.last.insert(entity.clone(), action.clone());
            }
            effective.push(resolved);
        }
        let tick = IntentTick {
            tick_id: self.open,
            intent_version: INTENT_VERSION,
            effective,
        };
        self.open = self.open.saturating_add(1);
        tick
    }

    fn fallback(&self, entity: &str, on_missing: OnMissing) -> EffectiveIntent {
        let (action, source) = match (on_missing, self.last.get(entity)) {
            (OnMissing::Hold, _) => (None, IntentSource::FallbackHold),
            (OnMissing::Repeat, Some(last)) => (Some(last.clone()), IntentSource::FallbackRepeat),
            (OnMissing::Repeat, None) => (None, IntentSource::FallbackNone),
        };
        EffectiveIntent {
            entity: entity.to_owned(),
            action,
            source,
            superseded: None,
        }
    }

    /// Submit the intents one tick of the per-user function mapping returned
    /// (#5967) through the function channel, each as its binding's user. A
    /// binding that took the default intent submits nothing, so its entity
    /// takes the fallback chain (§3). Returns each returning binding's
    /// `world.intend` answer, in mapping order.
    #[cfg(feature = "sandbox-exec")]
    pub fn submit_function_tick(
        &mut self,
        log: &crate::world_function_tick::FunctionTickLog,
    ) -> Vec<FunctionSubmission> {
        log.bindings
            .iter()
            .filter_map(|binding| match &binding.intent {
                crate::world_function_tick::TickIntent::Returned(document) => {
                    Some(FunctionSubmission {
                        user: binding.user.clone(),
                        name: binding.name.clone(),
                        answer: self.submit(Channel::Function, &binding.user, document),
                    })
                }
                crate::world_function_tick::TickIntent::Default => None,
            })
            .collect()
    }
}

/// One binding's submission from [`IntentResolver::submit_function_tick`].
#[cfg(feature = "sandbox-exec")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionSubmission {
    /// The binding's user.
    pub user: String,
    /// The binding's name.
    pub name: String,
    /// The `world.intend` answer.
    pub answer: Result<(), IntentRefusal>,
}

fn submitted(entity: &str, action: serde_json::Value, source: IntentSource) -> EffectiveIntent {
    EffectiveIntent {
        entity: entity.to_owned(),
        action: Some(action),
        source,
        superseded: None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn doc(tick: u64, entity: &str, action: serde_json::Value) -> Vec<u8> {
        serde_json::to_vec(&IntentDoc {
            intent_version: INTENT_VERSION,
            tick,
            entity: entity.to_owned(),
            action,
            expires_tick: tick,
        })
        .unwrap()
    }

    /// Sonic is human-driven; Tails is delegated to a function and holds when
    /// it has nothing to do.
    fn resolver() -> IntentResolver {
        let mut resolver = IntentResolver::new(10);
        resolver.configure(
            "sonic",
            EntityConfig {
                owner: "alice".into(),
                blending: Blending::HumanWins,
                on_missing: OnMissing::Repeat,
            },
        );
        resolver.configure(
            "tails",
            EntityConfig {
                owner: "alice".into(),
                blending: Blending::DelegateWins,
                on_missing: OnMissing::Hold,
            },
        );
        resolver
    }

    fn right() -> serde_json::Value {
        json!({ "move": { "dx": 1, "dy": 0 } })
    }

    fn left() -> serde_json::Value {
        json!({ "move": { "dx": -1, "dy": 0 } })
    }

    #[test]
    fn submissions_are_refused_with_the_world_intend_errors() {
        let mut resolver = resolver();
        assert_eq!(
            resolver.submit(Channel::Human, "alice", b"not json"),
            Err(IntentRefusal::Malformed)
        );
        let mut stale = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: 10,
            entity: "sonic".into(),
            action: right(),
            expires_tick: 11,
        };
        assert_eq!(
            resolver.submit_doc(Channel::Human, "alice", stale.clone()),
            Err(IntentRefusal::Malformed)
        );
        stale.expires_tick = 10;
        stale.intent_version = 2;
        assert_eq!(
            resolver.submit_doc(Channel::Human, "alice", stale),
            Err(IntentRefusal::Malformed)
        );
        assert_eq!(
            resolver.submit(Channel::Human, "alice", &doc(11, "sonic", right())),
            Err(IntentRefusal::Malformed)
        );
        assert_eq!(
            resolver.submit(Channel::Human, "bob", &doc(10, "sonic", right())),
            Err(IntentRefusal::EntityNotOwned)
        );
        assert_eq!(
            resolver.submit(Channel::Human, "alice", &doc(10, "knuckles", right())),
            Err(IntentRefusal::EntityNotOwned)
        );
        let unknown_field = br#"{"intent_version":1,"tick":10,"entity":"sonic","action":{},"expires_tick":10,"extra":1}"#;
        assert_eq!(
            resolver.submit(Channel::Human, "alice", unknown_field),
            Err(IntentRefusal::Malformed)
        );

        resolver.close();
        assert_eq!(resolver.open_tick(), 11);
        assert_eq!(
            resolver.submit(Channel::Human, "alice", &doc(10, "sonic", right())),
            Err(IntentRefusal::Late)
        );
    }

    #[test]
    fn human_wins_by_default_and_the_delegate_wins_when_configured() {
        let mut resolver = resolver();
        for entity in ["sonic", "tails"] {
            resolver
                .submit(Channel::Human, "alice", &doc(10, entity, right()))
                .unwrap();
            resolver
                .submit(Channel::Function, "alice", &doc(10, entity, left()))
                .unwrap();
        }
        let tick = resolver.close();
        assert_eq!(tick.tick_id, 10);
        assert_eq!(tick.intent_version, INTENT_VERSION);
        assert_eq!(
            tick.effective,
            vec![
                EffectiveIntent {
                    entity: "sonic".into(),
                    action: Some(right()),
                    source: IntentSource::Human,
                    superseded: Some(SupersededIntent {
                        action: left(),
                        source: Superseded::SupersededByHuman,
                    }),
                },
                EffectiveIntent {
                    entity: "tails".into(),
                    action: Some(left()),
                    source: IntentSource::Function,
                    superseded: Some(SupersededIntent {
                        action: right(),
                        source: Superseded::SupersededByDelegate,
                    }),
                },
            ]
        );
    }

    #[test]
    fn an_empty_slot_repeats_the_last_action_or_holds() {
        let mut resolver = resolver();
        let first = resolver.close();
        assert_eq!(first.effective[0].source, IntentSource::FallbackNone);
        assert_eq!(first.effective[0].action, None);
        assert_eq!(first.effective[1].source, IntentSource::FallbackHold);

        resolver
            .submit(Channel::Human, "alice", &doc(11, "sonic", right()))
            .unwrap();
        resolver
            .submit(Channel::Function, "alice", &doc(11, "tails", left()))
            .unwrap();
        resolver.close();

        // A resubmission in the window replaces the slot.
        resolver
            .submit(Channel::Human, "alice", &doc(12, "sonic", left()))
            .unwrap();
        resolver
            .submit(Channel::Human, "alice", &doc(12, "sonic", right()))
            .unwrap();
        let replaced = resolver.close();
        assert_eq!(replaced.effective[0].action, Some(right()));

        let quiet = resolver.close();
        assert_eq!(quiet.tick_id, 13);
        assert_eq!(quiet.effective[0].source, IntentSource::FallbackRepeat);
        assert_eq!(quiet.effective[0].action, Some(right()));
        assert_eq!(quiet.effective[1].source, IntentSource::FallbackHold);
        assert_eq!(quiet.effective[1].action, None);
        // A repeat is not a new effective action: it never refreshes itself.
        assert_eq!(resolver.last_action("sonic"), Some(&right()));
        assert_eq!(resolver.last_action("tails"), Some(&left()));
    }

    #[test]
    fn resolver_checkpoint_preserves_open_tick_slots_and_last_actions() {
        // Oracle: a host restart must resume the resolver's tick id, pending
        // human/function slots, and repeat fallback from the last closed tick.
        let mut before = resolver();
        before
            .submit(Channel::Human, "alice", &doc(10, "sonic", right()))
            .unwrap();
        before.close();
        before
            .submit(Channel::Function, "alice", &doc(11, "tails", left()))
            .unwrap();

        let encoded = serde_json::to_vec(&before.checkpoint()).unwrap();
        let checkpoint: IntentResolverCheckpoint = serde_json::from_slice(&encoded).unwrap();
        let mut after = IntentResolver::from_checkpoint(checkpoint).unwrap();
        assert_eq!(after.open_tick(), 11);
        assert_eq!(after.last_action("sonic"), Some(&right()));

        let tick = after.close();
        assert_eq!(tick.tick_id, 11);
        assert_eq!(tick.effective[0].source, IntentSource::FallbackRepeat);
        assert_eq!(tick.effective[0].action, Some(right()));
        assert_eq!(tick.effective[1].source, IntentSource::Function);
        assert_eq!(tick.effective[1].action, Some(left()));
    }

    #[test]
    fn the_replay_record_names_every_source() {
        let mut resolver = resolver();
        resolver
            .submit(Channel::Function, "alice", &doc(10, "tails", left()))
            .unwrap();
        let tick = resolver.close();
        let value = serde_json::to_value(&tick).unwrap();
        assert_eq!(value["effective"][0]["source"], "fallback:none");
        assert_eq!(value["effective"][1]["source"], "function");
        assert!(value["effective"][1].get("superseded").is_none());
        let round_trip: IntentTick = serde_json::from_value(value).unwrap();
        assert_eq!(round_trip, tick);

        resolver.remove("tails");
        assert_eq!(resolver.last_action("tails"), None);
        assert_eq!(resolver.close().effective.len(), 1);
    }

    #[cfg(feature = "sandbox-exec")]
    #[test]
    fn a_function_tick_feeds_the_function_channel() {
        use crate::world_function_tick::{BindingTick, FunctionTickLog, OutcomeRow, TickIntent};

        let mut resolver = resolver();
        let binding = |user: &str, name: &str, intent: TickIntent| BindingTick {
            user: user.into(),
            name: name.into(),
            row: OutcomeRow::NotPublished,
            intent,
            fuel: 0,
            strikes: 0,
            suspended: false,
        };
        let log = FunctionTickLog {
            tick: 10,
            boundaries: Vec::new(),
            bindings: vec![
                binding(
                    "alice",
                    "pilot",
                    TickIntent::Returned(doc(10, "tails", left())),
                ),
                binding(
                    "bob",
                    "pilot",
                    TickIntent::Returned(doc(10, "tails", right())),
                ),
                binding("alice", "idle", TickIntent::Default),
            ],
        };
        let answers = resolver.submit_function_tick(&log);
        assert_eq!(
            answers,
            vec![
                FunctionSubmission {
                    user: "alice".into(),
                    name: "pilot".into(),
                    answer: Ok(()),
                },
                FunctionSubmission {
                    user: "bob".into(),
                    name: "pilot".into(),
                    answer: Err(IntentRefusal::EntityNotOwned),
                },
            ]
        );
        let tick = resolver.close();
        assert_eq!(tick.effective[1].source, IntentSource::Function);
        assert_eq!(tick.effective[1].action, Some(left()));
    }

    mod world_intent_proptests {
        use super::*;
        use proptest::prelude::*;

        fn arb_blending() -> impl Strategy<Value = Blending> {
            prop_oneof![Just(Blending::HumanWins), Just(Blending::DelegateWins)]
        }

        fn arb_on_missing() -> impl Strategy<Value = OnMissing> {
            prop_oneof![Just(OnMissing::Repeat), Just(OnMissing::Hold)]
        }

        fn arb_channel() -> impl Strategy<Value = Channel> {
            prop_oneof![Just(Channel::Human), Just(Channel::Function)]
        }

        fn arb_action() -> impl Strategy<Value = serde_json::Value> {
            (any::<i32>(), "[a-z]{1,8}")
                .prop_map(|(n, tag)| serde_json::json!({ "tag": tag, "n": n }))
        }

        proptest! {
            #[test]
            fn intent_doc_json_roundtrip_and_unknown_field_rejection(
                tick in any::<u64>(),
                entity in "[a-z0-9_-]{1,20}",
                action in arb_action(),
            ) {
                let doc = IntentDoc {
                    intent_version: INTENT_VERSION,
                    tick,
                    entity,
                    action,
                    expires_tick: tick,
                };
                let bytes = serde_json::to_vec(&doc).unwrap();
                let decoded: IntentDoc = serde_json::from_slice(&bytes).unwrap();
                prop_assert_eq!(&decoded, &doc);

                // deny_unknown_fields must reject extra JSON keys.
                let mut val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("unexpected_extra".to_owned(), serde_json::json!(true));
                }
                let bad_bytes = serde_json::to_vec(&val).unwrap();
                prop_assert!(serde_json::from_slice::<IntentDoc>(&bad_bytes).is_err());
            }

            #[test]
            fn submit_doc_enforces_version_expiry_window_and_ownership(
                open_tick in 1u64..10_000,
                channel in arb_channel(),
                bad_version in 2u32..100,
                action in arb_action(),
            ) {
                let mut resolver = IntentResolver::new(open_tick);
                resolver.configure(
                    "ship",
                    EntityConfig {
                        owner: "alice".to_owned(),
                        blending: Blending::HumanWins,
                        on_missing: OnMissing::Repeat,
                    },
                );

                // Wrong schema version -> Malformed
                prop_assert_eq!(
                    resolver.submit_doc(
                        channel,
                        "alice",
                        IntentDoc {
                            intent_version: bad_version,
                            tick: open_tick,
                            entity: "ship".to_owned(),
                            action: action.clone(),
                            expires_tick: open_tick,
                        },
                    ),
                    Err(IntentRefusal::Malformed)
                );

                // expires_tick != tick -> Malformed
                prop_assert_eq!(
                    resolver.submit_doc(
                        channel,
                        "alice",
                        IntentDoc {
                            intent_version: INTENT_VERSION,
                            tick: open_tick,
                            entity: "ship".to_owned(),
                            action: action.clone(),
                            expires_tick: open_tick + 1,
                        },
                    ),
                    Err(IntentRefusal::Malformed)
                );

                // Past tick -> Late
                prop_assert_eq!(
                    resolver.submit_doc(
                        channel,
                        "alice",
                        IntentDoc {
                            intent_version: INTENT_VERSION,
                            tick: open_tick - 1,
                            entity: "ship".to_owned(),
                            action: action.clone(),
                            expires_tick: open_tick - 1,
                        },
                    ),
                    Err(IntentRefusal::Late)
                );

                // Future tick -> Malformed
                prop_assert_eq!(
                    resolver.submit_doc(
                        channel,
                        "alice",
                        IntentDoc {
                            intent_version: INTENT_VERSION,
                            tick: open_tick + 1,
                            entity: "ship".to_owned(),
                            action: action.clone(),
                            expires_tick: open_tick + 1,
                        },
                    ),
                    Err(IntentRefusal::Malformed)
                );

                // Wrong owner -> EntityNotOwned
                prop_assert_eq!(
                    resolver.submit_doc(
                        channel,
                        "bob",
                        IntentDoc {
                            intent_version: INTENT_VERSION,
                            tick: open_tick,
                            entity: "ship".to_owned(),
                            action,
                            expires_tick: open_tick,
                        },
                    ),
                    Err(IntentRefusal::EntityNotOwned)
                );
            }

            #[test]
            fn close_blending_fallback_and_checkpoint_roundtrip_preserve_state(
                open_tick in 0u64..10_000,
                blending in arb_blending(),
                on_missing in arb_on_missing(),
                human_action in arb_action(),
                func_action in arb_action(),
            ) {
                let mut resolver = IntentResolver::new(open_tick);
                resolver.configure(
                    "unit",
                    EntityConfig {
                        owner: "alice".to_owned(),
                        blending,
                        on_missing,
                    },
                );

                // Tick 1: both channels submit -> blending picks winner and records superseded.
                resolver
                    .submit_doc(
                        Channel::Human,
                        "alice",
                        IntentDoc {
                            intent_version: INTENT_VERSION,
                            tick: open_tick,
                            entity: "unit".to_owned(),
                            action: human_action.clone(),
                            expires_tick: open_tick,
                        },
                    )
                    .unwrap();
                resolver
                    .submit_doc(
                        Channel::Function,
                        "alice",
                        IntentDoc {
                            intent_version: INTENT_VERSION,
                            tick: open_tick,
                            entity: "unit".to_owned(),
                            action: func_action.clone(),
                            expires_tick: open_tick,
                        },
                    )
                    .unwrap();

                // Checkpoint round-trip before close must preserve pending slots and open tick.
                let cp_json = serde_json::to_vec(&resolver.checkpoint()).unwrap();
                let cp: IntentResolverCheckpoint = serde_json::from_slice(&cp_json).unwrap();
                let mut restored = IntentResolver::from_checkpoint(cp).unwrap();
                prop_assert_eq!(restored.open_tick(), open_tick);

                let t1 = restored.close();
                prop_assert_eq!(t1.tick_id, open_tick);
                prop_assert_eq!(restored.open_tick(), open_tick.saturating_add(1));
                prop_assert_eq!(t1.effective.len(), 1);
                let eff1 = &t1.effective[0];
                match blending {
                    Blending::HumanWins => {
                        prop_assert_eq!(eff1.source, IntentSource::Human);
                        prop_assert_eq!(eff1.action.as_ref(), Some(&human_action));
                        prop_assert_eq!(
                            eff1.superseded.as_ref().map(|s| s.source),
                            Some(Superseded::SupersededByHuman)
                        );
                    }
                    Blending::DelegateWins => {
                        prop_assert_eq!(eff1.source, IntentSource::Function);
                        prop_assert_eq!(eff1.action.as_ref(), Some(&func_action));
                        prop_assert_eq!(
                            eff1.superseded.as_ref().map(|s| s.source),
                            Some(Superseded::SupersededByDelegate)
                        );
                    }
                }

                // Tick 2: empty slot takes on_missing fallback.
                let t2 = restored.close();
                let eff2 = &t2.effective[0];
                match on_missing {
                    OnMissing::Repeat => {
                        prop_assert_eq!(eff2.source, IntentSource::FallbackRepeat);
                        prop_assert_eq!(&eff2.action, &eff1.action);
                    }
                    OnMissing::Hold => {
                        prop_assert_eq!(eff2.source, IntentSource::FallbackHold);
                        prop_assert!(eff2.action.is_none());
                    }
                }
            }
        }
    }
}
