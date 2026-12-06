//! The actor-side adapter from the per-user tick mapper to durable world
//! input events (#5964, #5967). The game program supplies a view for each
//! bound user; the actor keeps the mapping order, authors the resulting
//! Inputs as system journal entries, and never invents a participant token.

use super::*;
use crate::world_intent::{FunctionSubmission, IntentRefusal};

impl WorldActor {
    /// Run the installed function mapper and close the resulting intent tick
    /// after a `time.tick` event has been delivered. The resolver's open tick
    /// is the single tick id used by both the driver and the intent window.
    pub(super) async fn fire_function_tick(&mut self) {
        let (intent_tick, submissions) = {
            let (driver, resolver, program) = (
                &mut self.function_tick_driver,
                &mut self.intent_resolver,
                &mut self.program,
            );
            let (Some(driver), Some(resolver)) = (driver.as_mut(), resolver.as_mut()) else {
                return;
            };
            let log = driver.step(resolver.open_tick(), |user, binding| {
                program.function_view(user, binding)
            });
            let submissions = resolver
                .submit_function_tick(&log)
                .iter()
                .map(function_submission_json)
                .collect::<Vec<_>>();
            (resolver.close(), submissions)
        };

        if let Err(error) = self.persist_function_tick_runtime() {
            // The tick event itself is already journaled, but the private
            // function state must not advance without a durable checkpoint.
            // Fail closed before publishing an intent record that could not
            // be resumed consistently after a crash.
            self.storage_failed = true;
            tracing::error!("world function tick checkpoint failed: {error:#}");
            return;
        }

        let event = serde_json::json!({
            "cap": "world.intent.tick",
            "tick": intent_tick.tick_id,
            "intent_tick": intent_tick,
            "function_submissions": submissions,
        });
        // The resolved replay record is host-authored and journaled after
        // the time.tick event that opened the intent window.
        let _ = self.deliver(event.to_string()).await;
    }
}

fn function_submission_json(submission: &FunctionSubmission) -> serde_json::Value {
    let answer = match submission.answer {
        Ok(()) => serde_json::json!({"ok": true}),
        Err(refusal) => serde_json::json!({
            "ok": false,
            "error": intent_refusal_name(refusal),
        }),
    };
    serde_json::json!({
        "user": submission.user.as_str(),
        "binding": submission.name.as_str(),
        "answer": answer,
    })
}

const fn intent_refusal_name(refusal: IntentRefusal) -> &'static str {
    match refusal {
        IntentRefusal::Late => "late",
        IntentRefusal::Malformed => "malformed",
        IntentRefusal::EntityNotOwned => "entity_not_owned",
    }
}
