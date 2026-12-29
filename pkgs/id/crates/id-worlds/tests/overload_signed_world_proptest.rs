//! Property-based integration tests for `id_worlds::world::overload`
//! and `id_worlds::world::signed` (`Refs #20785`).
//!
//! ABI drift audit note (`Refs #20792`, `Refs #20785`): these property tests
//! exercise host-side `id_worlds::world::overload`
//! (`pkgs/id/crates/id-worlds/src/world/overload.rs`, `OVERLOAD_POLICY_VERSION = 1`)
//! and `id_worlds::world::signed`
//! (`pkgs/id/crates/id-worlds/src/world/signed.rs`, `MOVE_KIND`, `MoveChain`,
//! `sign_move`, `world_group`). They run strictly above the Wasm32 guest ABI
//! defined in `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, and
//! `pkgs/id/crates/id-worlds/src/sandbox.rs`, with no guest FFI or Roc
//! platform binding drift.

use id_worlds::chain::ChainError;
use id_worlds::world::HostCapacitySnapshot;
use id_worlds::world::hotness::{HotnessBand, HotnessReport};
use id_worlds::world::overload::{
    OVERLOAD_POLICY_VERSION, OverloadActions, OverloadController, OverloadLevel, OverloadReport,
};
use id_worlds::world::signed::{MOVE_KIND, MoveChain, sign_move, world_group};
use p2panda_core::SigningKey;
use proptest::prelude::*;

fn hotness(band: HotnessBand, samples: usize) -> HotnessReport {
    HotnessReport {
        band,
        fired: Vec::new(),
        samples,
    }
}

fn host_with_backlog(queued_bytes: u64, queued_age_ms: u64) -> HostCapacitySnapshot {
    let mut snap = HostCapacitySnapshot::default();
    snap.max_session_queued_bytes = queued_bytes;
    snap.oldest_session_queued_age_ms = queued_age_ms;
    snap
}

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}"
}

fn arb_blank_string() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![Just(' '), Just('\t'), Just('\n'), Just('\r')],
        0..8,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `OverloadController` escalates immediately on sustained hotness and
    /// backlog, refuses to step down without an 8-sample backlog-free healthy
    /// window, and recovers cleanly once sustained health holds.
    #[test]
    fn prop_overload_escalation_and_recovery_hysteresis(
        queued_bytes in 1u64..1_000_000u64,
        queued_age_ms in 1u64..60_000u64,
        short_samples in 0usize..8usize,
        recovery_samples in 8usize..24usize,
    ) {
        prop_assert_eq!(OVERLOAD_POLICY_VERSION, 1);
        prop_assert!(OverloadLevel::Healthy < OverloadLevel::Warning);
        prop_assert!(OverloadLevel::Warning < OverloadLevel::Critical);
        prop_assert!(OverloadLevel::Critical < OverloadLevel::RefusingNewWork);

        let mut controller = OverloadController::default();
        let backlog_host = host_with_backlog(queued_bytes, queued_age_ms);
        let clear_host = HostCapacitySnapshot::default();

        // Critical + backlog immediately enters RefusingNewWork.
        let peak = controller.observe(&hotness(HotnessBand::Critical, 3), &backlog_host);
        prop_assert_eq!(peak.level, OverloadLevel::RefusingNewWork);
        prop_assert_eq!(peak.policy_version, OVERLOAD_POLICY_VERSION);

        // Short healthy window (< 8 samples) must NOT step down.
        let held_short = controller.observe(&hotness(HotnessBand::Healthy, short_samples), &clear_host);
        prop_assert_eq!(held_short.level, OverloadLevel::RefusingNewWork);

        // Healthy window with lingering backlog must NOT step down either.
        let held_backlog = controller.observe(&hotness(HotnessBand::Healthy, recovery_samples), &backlog_host);
        prop_assert_eq!(held_backlog.level, OverloadLevel::RefusingNewWork);

        // Sustained healthy window (>= 8 samples) with zero backlog steps down.
        let recovered = controller.observe(&hotness(HotnessBand::Healthy, recovery_samples), &clear_host);
        prop_assert!(recovered.level < OverloadLevel::RefusingNewWork);
    }

    /// `OverloadActions` and `OverloadReport` round-trip through JSON cleanly
    /// and fail closed on unknown fields (`#[serde(deny_unknown_fields)]`).
    #[test]
    fn prop_overload_serde_roundtrip_and_deny_unknown_fields(
        band_idx in 0u8..3u8,
        samples in 0usize..16usize,
        queued_bytes in 0u64..4096u64,
    ) {
        let band = match band_idx {
            0 => HotnessBand::Healthy,
            1 => HotnessBand::Warning,
            _ => HotnessBand::Critical,
        };
        let mut controller = OverloadController::default();
        let report = controller.observe(&hotness(band, samples), &host_with_backlog(queued_bytes, 0));

        let report_json = match serde_json::to_string(&report) {
            Ok(json) => json,
            Err(err) => return Err(TestCaseError::fail(format!("report serialize failed: {err}"))),
        };
        let decoded_report: OverloadReport = match serde_json::from_str(&report_json) {
            Ok(val) => val,
            Err(err) => return Err(TestCaseError::fail(format!("report deserialize failed: {err}"))),
        };
        prop_assert_eq!(&decoded_report, &report);

        let actions_json = match serde_json::to_string(&report.actions) {
            Ok(json) => json,
            Err(err) => return Err(TestCaseError::fail(format!("actions serialize failed: {err}"))),
        };
        let decoded_actions: OverloadActions = match serde_json::from_str(&actions_json) {
            Ok(val) => val,
            Err(err) => return Err(TestCaseError::fail(format!("actions deserialize failed: {err}"))),
        };
        prop_assert_eq!(&decoded_actions, &report.actions);

        let poisoned_report = format!("{},\"unexpected_field\":true}}", &report_json[..report_json.len().saturating_sub(1)]);
        prop_assert!(serde_json::from_str::<OverloadReport>(&poisoned_report).is_err());

        let poisoned_actions = format!("{},\"unexpected_field\":true}}", &actions_json[..actions_json.len().saturating_sub(1)]);
        prop_assert!(serde_json::from_str::<OverloadActions>(&poisoned_actions).is_err());
    }

    /// `sign_move` rejects blank world IDs and empty inputs fail-closed for
    /// arbitrary signing keys and sequence numbers.
    #[test]
    fn prop_sign_move_rejects_blank_world_and_empty_input(
        key_bytes in any::<[u8; 32]>(),
        blank_world in arb_blank_string(),
        valid_world in arb_world_id(),
        input in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assert_eq!(MOVE_KIND, "world.move");
        let key = SigningKey::from_bytes(&key_bytes);

        let blank_err = sign_move(&key, &blank_world, 0, None, &input);
        prop_assert!(matches!(blank_err, Err(ChainError::BlankWorldId)));

        let empty_err = sign_move(&key, &valid_world, 0, None, b"");
        prop_assert!(matches!(empty_err, Err(ChainError::EmptyInput)));
    }

    /// Sequential signed moves advance `MoveChain` monotonically and reject
    /// replays, cross-world substitution, payload tampering, and wrong-author
    /// verification fail-closed.
    #[test]
    fn prop_move_chain_accepts_linear_sequence_and_rejects_forgery(
        key_bytes in any::<[u8; 32]>(),
        other_key_bytes in any::<[u8; 32]>(),
        world_a in arb_world_id(),
        world_b in arb_world_id(),
        moves in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..32), 1..=5),
    ) {
        prop_assume!(world_a != world_b);
        prop_assume!(key_bytes != other_key_bytes);
        prop_assert_eq!(world_group(&world_a), world_group(&world_a));
        prop_assert_ne!(world_group(&world_a), world_group(&world_b));

        let key = SigningKey::from_bytes(&key_bytes);
        let author = *key.verifying_key().as_bytes();
        let other_key = SigningKey::from_bytes(&other_key_bytes);
        let other_author = *other_key.verifying_key().as_bytes();

        let mut chain = MoveChain::new();
        let mut accepted_bytes = Vec::new();

        for (idx, payload) in moves.iter().enumerate() {
            let expected_seq = u32::try_from(idx).unwrap_or(u32::MAX);
            prop_assert_eq!(chain.next_seq(), expected_seq);

            let event = match sign_move(&key, &world_a, chain.next_seq(), chain.frontier(), payload) {
                Ok(ev) => ev,
                Err(err) => {
                    return Err(TestCaseError::fail(format!(
                        "sign_move seq {expected_seq} failed: {err}"
                    )));
                }
            };

            // Cross-world verification fails closed.
            prop_assert!(chain.verify(&event.bytes, &world_b, payload, &author).is_err());

            // Wrong bound author fails closed.
            prop_assert!(chain.verify(&event.bytes, &world_a, payload, &other_author).is_err());

            // Tampered payload fails closed.
            let mut tampered = payload.clone();
            if let Some(first) = tampered.first_mut() {
                *first = first.wrapping_add(1);
            }
            prop_assert!(chain.verify(&event.bytes, &world_a, &tampered, &author).is_err());

            // Valid verification and acceptance advances next_seq and frontier.
            let accepted = chain.verify_and_accept(&event.bytes, &world_a, payload, &author);
            prop_assert!(accepted.is_ok());
            prop_assert_eq!(chain.next_seq(), expected_seq.saturating_add(1));
            prop_assert!(chain.frontier().is_some());
            accepted_bytes.push((event.bytes, payload.clone()));
        }

        // Replaying any earlier accepted move must fail closed.
        for (old_bytes, old_payload) in &accepted_bytes {
            prop_assert!(chain.verify(old_bytes, &world_a, old_payload, &author).is_err());
        }
    }
}
