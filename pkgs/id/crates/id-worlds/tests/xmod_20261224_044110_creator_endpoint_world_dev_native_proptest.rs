//! Cross-module property-based tests for `creator_endpoint`, `world_dev`,
//! and `world_native` (`Refs #20785`).
//!
//! Covers `creator_endpoint` author/role authorization and opt-out filtering,
//! `world_native` ELF magic detection and `NativeLimits` invariants, and
//! (under `sandbox-exec`) `world_dev` `Debouncer` coalescing and source
//! discovery snapshot determinism.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::creator_dashboard::DashboardBuilder;
use id_worlds::creator_endpoint::{
    CallerAuth, ENDPOINT_SCHEMA_VERSION, EndpointError, EndpointRole, OptOutList, serve,
    serve_world, served_world_ids,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, Records};
use id_worlds::world_native::{NativeLimits, is_native_module};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn author_hex(seed: u8) -> String {
    encode_hex(
        &SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes(),
    )
}

fn minimal_journal(world_id: &str) -> Result<Vec<u8>, TestCaseError> {
    let entry = JournalEntry::Created {
        world_id: world_id.to_owned(),
        version: MAX_JOURNAL_VERSION,
    };
    let mut buf = serde_json::to_vec(&entry)
        .map_err(|e| TestCaseError::fail(format!("journal encode failed: {e}")))?;
    buf.push(b'\n');
    Ok(buf)
}

proptest! {
    #[test]
    fn creator_endpoint_enforces_auth_role_and_opt_out_partition(
        author_seed in 1_u8..120_u8,
        other_seed in 121_u8..250_u8,
        w1 in "[a-z][a-z0-9-]{2,12}",
        w2 in "[a-z][a-z0-9-]{2,12}",
        built_at_ms in 1_000_u64..1_000_000_u64,
    ) {
        prop_assume!(w1 != w2);
        let author = author_hex(author_seed);
        let other = author_hex(other_seed);

        let mut builder = DashboardBuilder::new(&author, built_at_ms)
            .map_err(|e| TestCaseError::fail(format!("DashboardBuilder::new failed: {e}")))?;
        let j1 = minimal_journal(&w1)?;
        let j2 = minimal_journal(&w2)?;
        builder
            .add_world(&w1, j1.as_slice(), &Records::new())
            .map_err(|e| TestCaseError::fail(format!("add_world w1 failed: {e}")))?;
        builder
            .add_world(&w2, j2.as_slice(), &Records::new())
            .map_err(|e| TestCaseError::fail(format!("add_world w2 failed: {e}")))?;
        let dash = builder.finish(None);

        let mut opt_out = OptOutList::new(&author)
            .map_err(|e| TestCaseError::fail(format!("OptOutList::new failed: {e}")))?;
        opt_out.opt_out(&w2);
        prop_assert!(opt_out.is_opted_out(&w2));
        prop_assert!(!opt_out.is_opted_out(&w1));
        prop_assert_eq!(served_world_ids(&dash, &opt_out), vec![w1.clone()]);

        // Unauthenticated, wrong author, and moderator role must all be rejected.
        prop_assert!(matches!(
            serve(&dash, None, &opt_out),
            Err(EndpointError::Unauthenticated)
        ));
        let wrong_caller = CallerAuth {
            author: other,
            role: EndpointRole::Author,
        };
        prop_assert!(matches!(
            serve(&dash, Some(&wrong_caller), &opt_out),
            Err(EndpointError::NotAuthor)
        ));
        let mod_caller = CallerAuth {
            author: author.clone(),
            role: EndpointRole::Moderator,
        };
        prop_assert!(serve(&dash, Some(&mod_caller), &opt_out).is_err());

        let ok_caller = CallerAuth {
            author,
            role: EndpointRole::Author,
        };
        let view = serve(&dash, Some(&ok_caller), &opt_out)
            .map_err(|e| TestCaseError::fail(format!("serve failed: {e}")))?;
        prop_assert_eq!(view.schema_version, ENDPOINT_SCHEMA_VERSION);
        prop_assert!(view.world(&w1).is_some());
        prop_assert!(view.world(&w2).is_none());
        prop_assert!(serve_world(&dash, Some(&ok_caller), &opt_out, &w1).is_ok());
        prop_assert!(serve_world(&dash, Some(&ok_caller), &opt_out, &w2).is_err());
    }

    #[test]
    fn creator_endpoint_opt_out_is_idempotent_across_world_sets(
        seed in 1_u8..250_u8,
        worlds in prop::collection::btree_set("[a-z][a-z0-9-]{2,10}", 1..6),
        opt_mask in any::<u8>(),
    ) {
        let author = author_hex(seed);
        let mut builder = DashboardBuilder::new(&author, 5_000)
            .map_err(|e| TestCaseError::fail(format!("DashboardBuilder::new failed: {e}")))?;
        for w in &worlds {
            let j = minimal_journal(w)?;
            builder
                .add_world(w, j.as_slice(), &Records::new())
                .map_err(|e| TestCaseError::fail(format!("add_world failed: {e}")))?;
        }
        let dash = builder.finish(None);

        let mut opt_out = OptOutList::new(&author)
            .map_err(|e| TestCaseError::fail(format!("OptOutList::new failed: {e}")))?;
        let mut expected_served = BTreeSet::new();
        for (idx, w) in worlds.iter().enumerate() {
            if (opt_mask >> (idx % 8)) & 1 == 1 {
                opt_out.opt_out(w);
                opt_out.opt_out(w); // idempotent repeat
                prop_assert!(opt_out.is_opted_out(w));
            } else {
                expected_served.insert(w.clone());
            }
        }
        let served: BTreeSet<String> = served_world_ids(&dash, &opt_out).into_iter().collect();
        prop_assert_eq!(served, expected_served);
    }

    #[test]
    fn world_native_elf_detection_and_limits_invariance(
        tail in prop::collection::vec(any::<u8>(), 0..64),
        raw in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let mut elf = b"\x7fELF".to_vec();
        elf.extend_from_slice(&tail);
        prop_assert!(is_native_module(&elf));

        let mut wasm = b"\x00asm".to_vec();
        wasm.extend_from_slice(&tail);
        prop_assert!(!is_native_module(&wasm));

        let expected = raw.len() >= 4 && raw[..4] == *b"\x7fELF";
        prop_assert_eq!(is_native_module(&raw), expected);

        let limits = NativeLimits::default();
        let cloned = limits.clone();
        prop_assert_eq!(limits.memory_bytes, cloned.memory_bytes);
        prop_assert_eq!(limits.cpu_seconds, cloned.cpu_seconds);
        prop_assert_eq!(limits.call_deadline, cloned.call_deadline);
    }

    #[cfg(feature = "sandbox-exec")]
    #[test]
    fn world_dev_debouncer_coalescing_and_due_boundaries(
        window_ms in 10_u64..1_000_u64,
        start_ms in 1_000_u64..50_000_u64,
        event_count in 1_usize..12_usize,
    ) {
        let mut debouncer = id_worlds::world_dev::Debouncer::new(window_ms);
        prop_assert!(!debouncer.is_pending());
        prop_assert!(!debouncer.due(start_ms));

        let mut last_ms = start_ms;
        for i in 0..event_count {
            last_ms = start_ms.saturating_add(i as u64);
            debouncer.note_event(last_ms);
        }
        prop_assert!(debouncer.is_pending());
        prop_assert!(!debouncer.due(last_ms.saturating_add(window_ms - 1)));
        prop_assert!(debouncer.due(last_ms.saturating_add(window_ms)));

        let coalesced = debouncer.take();
        prop_assert_eq!(coalesced, event_count);
        prop_assert!(!debouncer.is_pending());
        // The first event starts a burst. Only subsequent events fold into it.
        prop_assert_eq!(debouncer.total_coalesced(), event_count - 1);
        prop_assert_eq!(debouncer.take(), 0);

        let next_ms = last_ms + window_ms + 1;
        debouncer.note_event(next_ms);
        prop_assert_eq!(debouncer.total_coalesced(), event_count - 1);
        debouncer.note_event(next_ms + 1);
        prop_assert_eq!(debouncer.take(), 2);
        prop_assert_eq!(debouncer.total_coalesced(), event_count);
    }

    #[cfg(feature = "sandbox-exec")]
    #[test]
    fn world_dev_discover_sources_snapshot_id_and_rescan_changed(
        body_a in "[a-zA-Z0-9 _]{1,40}",
        body_b in "[a-zA-Z0-9 _]{1,40}",
    ) {
        prop_assume!(body_a != body_b);
        let dir = tempfile::TempDir::new()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let main_path = dir.path().join("main.roc");
        std::fs::write(&main_path, format!("app [main] {{}}\n# {body_a}\n"))
            .map_err(|e| TestCaseError::fail(format!("write main.roc failed: {e}")))?;

        let sources = id_worlds::world_dev::discover_sources(dir.path())
            .map_err(|e| TestCaseError::fail(format!("discover_sources failed: {e}")))?;
        let snap_a = sources.snapshot_id();
        prop_assert_eq!(&snap_a, &sources.snapshot_id());

        let unchanged = id_worlds::world_dev::rescan_changed(dir.path(), &snap_a)
            .map_err(|e| TestCaseError::fail(format!("rescan_changed unchanged failed: {e}")))?;
        prop_assert!(unchanged.is_none());

        std::fs::write(&main_path, format!("app [main] {{}}\n# {body_b}\n"))
            .map_err(|e| TestCaseError::fail(format!("rewrite main.roc failed: {e}")))?;
        let changed = id_worlds::world_dev::rescan_changed(dir.path(), &snap_a)
            .map_err(|e| TestCaseError::fail(format!("rescan_changed changed failed: {e}")))?;
        let Some(new_sources) = changed else {
            return Err(TestCaseError::fail("expected rescan_changed to detect edit"));
        };
        prop_assert_ne!(new_sources.snapshot_id(), snap_a);
    }
}
