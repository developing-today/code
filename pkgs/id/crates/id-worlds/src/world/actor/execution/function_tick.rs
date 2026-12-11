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

        let event = serde_json::json!({
            "cap": "world.intent.tick",
            "tick": intent_tick.tick_id,
            "intent_tick": intent_tick,
            "function_submissions": submissions,
        });
        let text = event.to_string();
        if let Err(error) = self.prepare_function_tick_runtime(Some(text.clone())) {
            self.storage_failed = true;
            tracing::error!("world function tick prepare failed: {error:#}");
            return;
        }
        // Keep pending on every failure, including fuel refusal: continuing
        // would overwrite the only durable copy of this resolved intent.
        if !self.deliver(text).await.delivered() {
            self.storage_failed = true;
            return;
        }
        if let Err(error) = self.persist_function_tick_runtime() {
            self.storage_failed = true;
            tracing::error!("world function tick commit checkpoint failed: {error:#}");
        }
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rejected_function_intent_keeps_pending_and_fails_writer_closed() {
        // Oracle: failed guest delivery cannot clear the write-ahead intent
        // or permit a subsequent tick to overwrite its advanced private state.
        struct RejectIntent;
        impl WorldProgram for RejectIntent {
            fn update(&mut self, event: &WorldEvent) -> Result<()> {
                if let WorldEventKind::System { event } = &event.kind {
                    let value: serde_json::Value = serde_json::from_str(event)?;
                    anyhow::ensure!(value["cap"] != "world.intent.tick", "intent rejected");
                }
                Ok(())
            }
        }
        let dir = tempfile::TempDir::new().unwrap();
        let (journal, _) = crate::world_store::FileJournal::open(
            &dir.path().join("journal.jsonl"),
            "reject-intent",
        )
        .unwrap();
        let mut actor = WorldActor::for_test(
            WorldCore::new("reject-intent", WorldLimits::default()).unwrap(),
            Box::new(RejectIntent),
            Some(Box::new(journal)),
        );
        let (reply, response) = tokio::sync::oneshot::channel();
        actor
            .handle(WorldCommand::InstallFunctionTickRuntime {
                driver: crate::world_function_tick::FunctionTickDriver::new(
                    crate::world_function_host::FunctionHost::new(
                        crate::sandbox::SandboxLimits::default(),
                    ),
                ),
                resolver: crate::world_intent::IntentResolver::new(7),
                reply,
            })
            .await;
        response.await.unwrap().unwrap();
        assert!(
            actor
                .deliver(
                    serde_json::json!({"cap": "time.tick", "interval": 20, "now": 1}).to_string()
                )
                .await
                .delivered()
        );
        actor.fire_function_tick().await;
        assert!(actor.storage_failed);
        let runtime = crate::world_store::load_function_tick_runtime(
            dir.path(),
            crate::sandbox::SandboxLimits::default(),
            actor.journal.as_mut().unwrap().as_mut(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(runtime.resolver.open_tick(), 8);
        assert!(runtime.pending_intent.is_some());
        let checkpoint = std::fs::read(dir.path().join("function-tick-runtime.json")).unwrap();
        assert!(
            !actor
                .deliver(serde_json::json!({"cap": "time.tick"}).to_string())
                .await
                .delivered()
        );
        assert_eq!(
            std::fs::read(dir.path().join("function-tick-runtime.json")).unwrap(),
            checkpoint
        );
    }
}

const fn intent_refusal_name(refusal: IntentRefusal) -> &'static str {
    match refusal {
        IntentRefusal::Late => "late",
        IntentRefusal::Malformed => "malformed",
        IntentRefusal::EntityNotOwned => "entity_not_owned",
    }
}
