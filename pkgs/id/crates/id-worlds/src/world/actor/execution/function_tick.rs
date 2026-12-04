//! The actor-side adapter from the per-user tick mapper to durable world
//! input events (#5964, #5967). The game program supplies a view for each
//! bound user; the actor keeps the mapping order, authors the resulting
//! Inputs as system journal entries, and never invents a participant token.

use super::*;
use crate::world_function_tick::{BindingTick, OutcomeRow, TickIntent};

impl WorldActor {
    /// Run the installed function mapper after a `time.tick` event has been
    /// delivered. `tick_id` is the journal ordinal after that event, so the
    /// driver's rotation is deterministic and changes only when the world
    /// has advanced.
    pub(super) async fn fire_function_tick(&mut self, tick_id: u64) {
        let bindings = {
            let (driver, program) = (&mut self.function_tick_driver, &mut self.program);
            let Some(driver) = driver.as_mut() else {
                return;
            };
            driver
                .step(tick_id, |user, binding| {
                    program.function_view(user, binding)
                })
                .bindings
        };

        for binding in bindings {
            let input = function_intent_input(tick_id, &binding);
            // This is an ordinary host delivery: a refused or failed update
            // follows the existing system-event path and is not retried.
            let _ = self.deliver_function_input(input).await;
        }
    }
}

fn function_intent_input(tick_id: u64, binding: &BindingTick) -> Vec<u8> {
    let intent = match &binding.intent {
        TickIntent::Returned(data) => serde_json::json!({
            "kind": "returned",
            "data": data,
        }),
        TickIntent::Default => serde_json::json!({"kind": "default"}),
    };
    let outcome = match &binding.row {
        OutcomeRow::Success { .. } => "success",
        OutcomeRow::FuelExhausted { .. } => "fuel_exhausted",
        OutcomeRow::Crash { .. } => "crash",
        OutcomeRow::AwaitingRecovery { .. } => "awaiting_recovery",
        OutcomeRow::InputRefused { .. } => "input_refused",
        OutcomeRow::BudgetExhausted { .. } => "budget_exhausted",
        OutcomeRow::NotPublished => "not_published",
        OutcomeRow::Suspended => "suspended",
    };
    serde_json::json!({
        "version": 1,
        "kind": "function_intent",
        "tick": tick_id,
        "user": binding.user.as_str(),
        "binding": binding.name.as_str(),
        "outcome": outcome,
        "intent": intent,
    })
    .to_string()
    .into_bytes()
}
