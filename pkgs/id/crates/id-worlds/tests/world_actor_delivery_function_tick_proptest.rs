//! Property-based tests for `world::actor::execution::{delivery, function_tick}`
//! covering isolated schedule delivery refusal, guest update failure handling,
//! and `IntentResolver` tick progression invariants (Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::sync::{Arc, Mutex};

use id_worlds::world::{
    WorldCore, WorldEvent, WorldEventKind, WorldHandle, WorldLimits, WorldProgram, WorldScopes,
};
use id_worlds::world_intent::IntentResolver;
use proptest::prelude::*;

struct RecordingOrFailingProgram {
    fail_on_input: bool,
    seen_inputs: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl WorldProgram for RecordingOrFailingProgram {
    fn update(&mut self, event: &WorldEvent) -> anyhow::Result<()> {
        if let WorldEventKind::Input(bytes) = &event.kind {
            if self.fail_on_input {
                anyhow::bail!("simulated guest update rejection");
            }
            self.seen_inputs.lock().unwrap().push(bytes.clone());
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn world_handle_isolated_deliver_schedule_is_refused_and_keeps_program_healthy(
        source in "[a-z0-9_-]{1,24}",
        id in "[a-z0-9_-]{1,24}",
        at_ms in any::<u64>(),
        late in any::<bool>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let core = WorldCore::new("deliver-iso-prop", WorldLimits::default()).unwrap();
            let handle = WorldHandle::spawn(core);

            // Default-isolated worlds refuse inbound cross-world schedule delivery
            // cleanly without degrading program health.
            let accepted = handle.deliver_schedule(source, id, at_ms, late).await.unwrap();
            assert!(!accepted);
            assert!(handle.program_healthy().await.unwrap());
        });
    }

    #[test]
    fn world_handle_input_delivery_records_or_isolates_guest_failure(
        payload in prop::collection::vec(any::<u8>(), 1..64),
        fail_on_input in any::<bool>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let seen = Arc::new(Mutex::new(Vec::new()));
            let core = WorldCore::new("deliver-input-prop", WorldLimits::default()).unwrap();
            let handle = WorldHandle::spawn_with_program(
                core,
                Box::new(RecordingOrFailingProgram {
                    fail_on_input,
                    seen_inputs: seen.clone(),
                }),
            );
            let (_participant, token) = handle
                .issue("driver", WorldScopes::JOIN.union(WorldScopes::INPUT))
                .await
                .unwrap();

            let res = handle.input(token, payload.clone()).await;
            if fail_on_input {
                assert!(res.is_err());
                assert!(seen.lock().unwrap().is_empty());
            } else {
                let ev = res.unwrap();
                assert_eq!(ev.kind, WorldEventKind::Input(payload.clone()));
                assert_eq!(*seen.lock().unwrap(), vec![payload]);
                assert!(handle.program_healthy().await.unwrap());
            }
        });
    }

    #[test]
    fn intent_resolver_tick_advances_monotonically_and_checkpoints_roundtrip(
        initial_tick in 0u64..(u64::MAX - 16),
        steps in 1usize..=8,
    ) {
        let mut resolver = IntentResolver::new(initial_tick);
        prop_assert_eq!(resolver.open_tick(), initial_tick);

        for offset in 0..steps {
            let expected_tick = initial_tick + (offset as u64);
            let closed = resolver.close();
            prop_assert_eq!(closed.tick_id, expected_tick);
            prop_assert_eq!(resolver.open_tick(), expected_tick + 1);
        }

        let cp = resolver.checkpoint();
        let restored = IntentResolver::from_checkpoint(cp).unwrap();
        prop_assert_eq!(restored.open_tick(), resolver.open_tick());
    }
}
