//! Cross-module property-based tests for `world_memo`, `world_profile`,
//! and `world_terminal` (`id-worlds` audit run `20261224-003710`).

use id_sync::rich_profile::InterpolationCadence;
use id_worlds::world_cache::CacheScope;
use id_worlds::world_memo::{
    MemoEligibility, MemoKeyInput, MemoLookup, MemoStoreOutcome, MemoValue, PureCallMemo,
    content_hash, memo_key,
};
use id_worlds::world_profile::{MAX_CACHED_ASSETS, MAX_RETAINED_DELTAS, RichReplicaTracker};
use id_worlds::world_terminal::{
    DisplayMode, PresentationTier, TerminalProfile, TextDelta, TierPresenter,
};
use proptest::prelude::*;

fn sample_memo_input(
    artifact: String,
    interface: String,
    prior: String,
    input: String,
    engine: String,
    hw: String,
) -> MemoKeyInput {
    MemoKeyInput {
        artifact_hash: artifact,
        interface_hash: interface,
        prior_snapshot_hash: prior,
        input_hash: input,
        engine_config: engine,
        hardware_class: hw,
    }
}

proptest! {
    /// `world_memo::memo_key` is deterministic and sensitive to input changes,
    /// and `MemoEligibility` requires both `certified_pure` and an empty grant set.
    #[test]
    fn world_memo_key_sensitivity_and_eligibility_gate(
        artifact in "[0-9a-f]{8}",
        interface in "[0-9a-f]{8}",
        prior in "[0-9a-f]{8}",
        input_a in "[0-9a-f]{8}",
        input_b in "[0-9a-f]{8}",
        grant in "[a-z]{3,10}",
    ) {
        prop_assume!(input_a != input_b);
        let ka = sample_memo_input(
            artifact.clone(),
            interface.clone(),
            prior.clone(),
            input_a,
            "wasmtime-49".to_owned(),
            "x86_64".to_owned(),
        );
        let kb = sample_memo_input(
            artifact,
            interface,
            prior,
            input_b,
            "wasmtime-49".to_owned(),
            "x86_64".to_owned(),
        );
        prop_assert_eq!(memo_key(&ka), memo_key(&ka));
        prop_assert_ne!(memo_key(&ka), memo_key(&kb));

        let pure_empty = MemoEligibility::new(true, std::iter::empty::<String>());
        let pure_with_grant = MemoEligibility::new(true, [grant]);
        let impure_empty = MemoEligibility::new(false, std::iter::empty::<String>());
        prop_assert!(pure_empty.is_eligible());
        prop_assert!(!pure_with_grant.is_eligible());
        prop_assert!(!impure_empty.is_eligible());
    }

    /// `PureCallMemo` round-trips eligible pure call outputs and snapshots,
    /// refuses ineligible calls, and enforces author-scope isolation.
    #[test]
    fn world_memo_store_lookup_and_ineligible_refusal(
        output in prop::collection::vec(any::<u8>(), 1..64),
        next_snapshot in prop::collection::vec(any::<u8>(), 1..64),
        artifact in "[0-9a-f]{10}",
        input_h in "[0-9a-f]{10}",
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let budget = u64::try_from(output.len().saturating_add(next_snapshot.len()))
            .unwrap_or(0)
            .saturating_add(128);
        let Ok(memo) = PureCallMemo::open(dir.path().to_path_buf(), budget) else {
            return Err(TestCaseError::fail("failed to open PureCallMemo"));
        };
        let key_in = sample_memo_input(
            artifact,
            "iface01".to_owned(),
            "snap00".to_owned(),
            input_h,
            "wasmtime-49".to_owned(),
            "x86_64".to_owned(),
        );
        let value = MemoValue {
            output: output.clone(),
            next_snapshot: next_snapshot.clone(),
        };

        let ineligible = MemoEligibility::new(false, std::iter::empty::<String>());
        let Ok(refused) = memo.store(&key_in, "alice", CacheScope::Author, &ineligible, &value) else {
            return Err(TestCaseError::fail("ineligible store returned Err"));
        };
        prop_assert_eq!(refused, MemoStoreOutcome::Ineligible);
        prop_assert_eq!(memo.entry_count(), 0);

        let eligible = MemoEligibility::new(true, std::iter::empty::<String>());
        let Ok(stored) = memo.store(&key_in, "alice", CacheScope::Author, &eligible, &value) else {
            return Err(TestCaseError::fail("eligible store failed"));
        };
        prop_assert_eq!(stored, MemoStoreOutcome::Stored);

        let Ok(hit) = memo.lookup(&key_in, "alice", &eligible) else {
            return Err(TestCaseError::fail("lookup for alice failed"));
        };
        match hit {
            MemoLookup::Hit { value: got, entry } => {
                prop_assert_eq!(&got.output, &output);
                prop_assert_eq!(&got.next_snapshot, &next_snapshot);
                prop_assert_eq!(entry.output_hash, content_hash(&output));
                prop_assert_eq!(entry.next_snapshot_hash, content_hash(&next_snapshot));
            }
            MemoLookup::Miss => {
                return Err(TestCaseError::fail("expected Hit for storing author"));
            }
        }
        let Ok(other) = memo.lookup(&key_in, "bob", &eligible) else {
            return Err(TestCaseError::fail("lookup for bob failed"));
        };
        prop_assert!(matches!(other, MemoLookup::Miss));
    }

    /// `RichReplicaTracker::new` validates room IDs and initializes clean
    /// replica state with bounded cache constants.
    #[test]
    fn world_profile_tracker_init_and_bounds(
        room in "[a-z][a-z0-9-]{2,20}",
    ) {
        prop_assert_eq!(MAX_CACHED_ASSETS, 256);
        prop_assert_eq!(MAX_RETAINED_DELTAS, 128);

        let cadence = InterpolationCadence { target_hz: 30, tick_rate_hz: 30, max_extrapolation_ms: 100, jitter_buffer_frames: 2 };
        let Ok(tracker) = RichReplicaTracker::new(room.clone(), cadence) else {
            return Err(TestCaseError::fail("valid room_id should initialize RichReplicaTracker"));
        };
        prop_assert_eq!(tracker.room_id(), room.as_str());
        prop_assert!(!tracker.has_snapshot());
        prop_assert_eq!(tracker.epoch(), 0);
        prop_assert_eq!(tracker.head_seq(), 0);
        prop_assert_eq!(tracker.entity_count(), 0);
        prop_assert!(tracker.asset_cache().is_empty());
        prop_assert!(tracker.prefetch_rooms().is_empty());
        prop_assert!(tracker.prefetch_cabinets().is_empty());

        prop_assert!(RichReplicaTracker::new(String::new(), cadence).is_err());
    }

    /// `TextDelta::between` + `TextDelta::apply` is an exact reconstruction
    /// over arbitrary line vectors, and identical frames yield an empty delta.
    #[test]
    fn world_terminal_text_delta_exact_reconstruction(
        prev in prop::collection::vec("[ -~]{0,40}", 0..16),
        next in prop::collection::vec("[ -~]{0,40}", 0..16),
    ) {
        let delta = TextDelta::between(&prev, &next);
        prop_assert_eq!(delta.apply(&prev), next);

        let noop = TextDelta::between(&prev, &prev);
        prop_assert_eq!(noop.apply(&prev), prev.clone());
        if !prev.is_empty() {
            prop_assert!(noop.is_empty());
        }
    }

    /// `DisplayMode::parse` round-trips `DisplayMode::name`, `TerminalProfile::tier`
    /// respects capability gating, and `TierPresenter::for_mode(..., DisplayMode::Text)`
    /// emits no ANSI escape bytes.
    #[test]
    fn world_terminal_mode_parse_tier_and_text_escape_free(
        cpr in any::<bool>(),
        indexed in any::<bool>(),
        kitty in any::<bool>(),
        sixel in any::<bool>(),
        sync_out in any::<bool>(),
        lines in prop::collection::vec("[a-zA-Z0-9 _.,:-]{0,30}", 1..8),
    ) {
        for mode in [
            DisplayMode::Auto,
            DisplayMode::Alternate,
            DisplayMode::Primary,
            DisplayMode::Text,
        ] {
            prop_assert_eq!(DisplayMode::parse(mode.name()), Some(mode));
        }
        prop_assert!(DisplayMode::parse("nonexistent-mode").is_none());

        let profile = TerminalProfile {
            cursor_position_report: cpr,
            indexed_color: indexed,
            kitty_graphics: kitty,
            sixel_graphics: sixel,
            synchronized_output: sync_out,
            kitty_keyboard: false,
            kitty_png: false,
            kitty_rgba: false,
            kitty_rgba_zlib: false,
            kitty_unicode_placeholders: false,
            mouse_sgr: false,
            mouse_any_event: false,
            mouse_pixels: false,
            cell_pixels: None,
        };
        let tier = profile.tier();
        if (kitty || sixel) && sync_out {
            prop_assert_eq!(tier, PresentationTier::Tier1);
        } else if cpr && indexed {
            prop_assert_eq!(tier, PresentationTier::Tier2);
        } else {
            prop_assert_eq!(tier, PresentationTier::Tier3);
        }

        let mut presenter = TierPresenter::for_mode(profile, DisplayMode::Text);
        let rendered = presenter.render_lines(&lines);
        prop_assert!(!rendered.contains('\x1b'));
        prop_assert_eq!(presenter.counters().frames, 1);
    }
}
