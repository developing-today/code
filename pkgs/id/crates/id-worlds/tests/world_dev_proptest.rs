//! Property-based integration tests for `id_worlds::world_dev`
//! (`pkgs/id/crates/id-worlds/src/world_dev.rs`).
//!
//! Covers pure deterministic contracts of the local authoring loop:
//! `DevSources::snapshot_id`, `declared_platform_path`, `Debouncer`,
//! `known_snapshot_after_candidate`, `parse_fuzz_decl`, and `fuzz_case_inputs`.

#![cfg(feature = "sandbox-exec")]

use std::path::PathBuf;

use id_worlds::world_dev::{
    Debouncer, DevSources, FuzzDecl, MAX_FUZZ_SEQUENCE, declared_platform_path, fuzz_case_inputs,
    known_snapshot_after_candidate, parse_fuzz_decl,
};
use proptest::prelude::*;

fn arb_filename() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{0,10}\\.roc"
}

fn arb_source_text() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_ \t\n.,:/-]{0,64}"
}

fn arb_platform_path() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_./-]{1,32}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `DevSources::snapshot_id` is deterministic, 64-char lowercase hex,
    /// invariant to `dir`, and sensitive to any file content edit or file order swap.
    #[test]
    fn snapshot_id_is_deterministic_dir_independent_and_edit_sensitive(
        main_body in arb_source_text(),
        extra_name in arb_filename().prop_filter("distinct from main.roc", |n| n != "main.roc"),
        extra_body in arb_source_text(),
        dir_a in "[a-z]{1,8}",
        dir_b in "[a-z]{1,8}",
    ) {
        let src_a = DevSources {
            dir: PathBuf::from(dir_a),
            files: vec![
                ("main.roc".to_owned(), main_body.clone()),
                (extra_name.clone(), extra_body.clone()),
            ],
        };
        let src_b = DevSources {
            dir: PathBuf::from(dir_b),
            files: vec![
                ("main.roc".to_owned(), main_body.clone()),
                (extra_name.clone(), extra_body.clone()),
            ],
        };
        let id_a = src_a.snapshot_id();
        let id_b = src_b.snapshot_id();

        prop_assert_eq!(&id_a, &id_b);
        prop_assert_eq!(id_a.len(), 64);
        prop_assert!(id_a.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        // Mutating content must change the snapshot id.
        let mut mutated_body = extra_body;
        mutated_body.push('!');
        let src_mut = DevSources {
            dir: src_a.dir.clone(),
            files: vec![
                ("main.roc".to_owned(), main_body.clone()),
                (extra_name.clone(), mutated_body),
            ],
        };
        prop_assert_ne!(id_a.clone(), src_mut.snapshot_id());

        // Reordering distinct files must change the snapshot id.
        let src_swapped = DevSources {
            dir: src_a.dir,
            files: vec![
                (extra_name, src_b.files[1].1.clone()),
                ("main.roc".to_owned(), main_body),
            ],
        };
        prop_assert_ne!(id_a, src_swapped.snapshot_id());
    }

    /// `declared_platform_path` extracts the quoted path after a word-bounded
    /// `platform` keyword in the header and ignores `platform "..."` strings
    /// appearing after an LF blank-line separator (`\n\n`).
    #[test]
    fn declared_platform_path_respects_header_boundary_and_word_bounds(
        header_path in arb_platform_path(),
        body_path in arb_platform_path(),
        prefix_word in "[a-z]{1,8}",
    ) {
        let with_header = format!(
            "app [main] {{ pf: platform \"{header_path}\" }}\n\nmain = \"platform \\\"{body_path}\\\"\"\n"
        );
        prop_assert_eq!(declared_platform_path(&with_header), Some(header_path));

        // After `\n\n`, a `platform "..."` in the body must not be picked up.
        let body_only = format!(
            "app [main] {{}}\n\nmsg = platform \"{body_path}\"\n"
        );
        prop_assert_eq!(declared_platform_path(&body_only), None);

        // Identifier-prefixed `myplatform "..."` must not match as a word boundary.
        let prefixed = format!(
            "app [main] {{ pf: {prefix_word}platform \"{body_path}\" }}\n"
        );
        prop_assert_eq!(declared_platform_path(&prefixed), None);
    }

    /// `Debouncer` coalesces monotonic bursts, enforces trailing window and
    /// `max_wait_ms` bounds, and resets pending state cleanly on `take()`.
    #[test]
    fn debouncer_monotonic_burst_coalescing_and_deadlines(
        window_ms in 1_u64..=500,
        max_wait_ms in 1_u64..=1_000,
        start_ms in 0_u64..=10_000,
        deltas in prop::collection::vec(0_u64..=50, 1..=20),
    ) {
        let mut debouncer = Debouncer::new(window_ms);
        prop_assert!(!debouncer.is_pending());
        prop_assert!(!debouncer.due(start_ms));
        prop_assert!(!debouncer.due_with_max_wait(start_ms, max_wait_ms));
        prop_assert_eq!(debouncer.total_coalesced(), 0);

        let mut now = start_ms;
        for delta in &deltas {
            now = now.saturating_add(*delta);
            debouncer.note_event(now);
        }
        let first_event_ms = start_ms.saturating_add(deltas[0]);
        let last_event_ms = now;

        prop_assert!(debouncer.is_pending());
        prop_assert_eq!(debouncer.total_coalesced(), deltas.len().saturating_sub(1));

        // Strictly before the trailing window elapses, `due` must be false.
        let before_window = last_event_ms.saturating_add(window_ms - 1);
        prop_assert!(!debouncer.due(before_window));

        // At or after the trailing window, both `due` and `due_with_max_wait` are true.
        let at_window = last_event_ms.saturating_add(window_ms);
        prop_assert!(debouncer.due(at_window));
        prop_assert!(debouncer.due_with_max_wait(at_window, max_wait_ms));

        // At or after `first_event_ms + max_wait_ms`, `due_with_max_wait` is true.
        let at_max_wait = first_event_ms.saturating_add(max_wait_ms);
        prop_assert!(debouncer.due_with_max_wait(at_max_wait, max_wait_ms));

        let taken = debouncer.take();
        prop_assert_eq!(taken, deltas.len());
        prop_assert!(!debouncer.is_pending());
        prop_assert!(!debouncer.due(at_window.saturating_add(window_ms)));
        prop_assert_eq!(debouncer.take(), 0);
    }

    /// `known_snapshot_after_candidate` always advances to `candidate_snapshot_id`
    /// regardless of `current_snapshot_id`.
    #[test]
    fn known_snapshot_after_candidate_always_returns_candidate(
        candidate in "[0-9a-f]{64}",
        current in "[0-9a-f]{64}",
    ) {
        prop_assert_eq!(
            known_snapshot_after_candidate(&candidate, &current),
            candidate
        );
    }

    /// `parse_fuzz_decl` accepts valid v1 declarations with non-empty bounded
    /// alphabets, rejects non-v1 versions and empty alphabets, and
    /// `fuzz_case_inputs` produces deterministic, non-empty, bounded sequences
    /// drawn strictly from `decl.inputs`.
    #[test]
    fn parse_fuzz_decl_and_fuzz_case_inputs_determinism(
        alphabet in prop::collection::vec("[a-z0-9 _-]{1,16}", 1..=8),
        fuzz_seed in any::<u64>(),
        case_idx in any::<u32>(),
        bad_version in (0_u32..=10).prop_filter("not version 1", |v| *v != 1),
    ) {
        let valid_json = serde_json::json!({
            "version": 1,
            "inputs": alphabet,
            "invariants": [],
        });
        let valid_text = serde_json::to_string(&valid_json)
            .map_err(|err| TestCaseError::fail(format!("serialize valid decl: {err}")))?;
        let decl: FuzzDecl = parse_fuzz_decl(&valid_text)
            .map_err(|err| TestCaseError::fail(format!("parse_fuzz_decl failed: {err}")))?;
        prop_assert_eq!(decl.version, 1);
        prop_assert_eq!(&decl.inputs, &alphabet);

        let seq_a = fuzz_case_inputs(&decl, fuzz_seed, case_idx);
        let seq_b = fuzz_case_inputs(&decl, fuzz_seed, case_idx);
        prop_assert_eq!(&seq_a, &seq_b);
        prop_assert!(!seq_a.is_empty());
        prop_assert!(seq_a.len() <= MAX_FUZZ_SEQUENCE);
        for item in &seq_a {
            prop_assert!(alphabet.contains(item));
        }

        // Wrong version must be rejected.
        let bad_ver_json = serde_json::json!({
            "version": bad_version,
            "inputs": alphabet,
        });
        let bad_ver_text = serde_json::to_string(&bad_ver_json)
            .map_err(|err| TestCaseError::fail(format!("serialize bad version: {err}")))?;
        prop_assert!(parse_fuzz_decl(&bad_ver_text).is_err());

        // Empty input alphabet must be rejected.
        let empty_json = serde_json::json!({
            "version": 1,
            "inputs": Vec::<String>::new(),
        });
        let empty_text = serde_json::to_string(&empty_json)
            .map_err(|err| TestCaseError::fail(format!("serialize empty inputs: {err}")))?;
        prop_assert!(parse_fuzz_decl(&empty_text).is_err());
    }
}
