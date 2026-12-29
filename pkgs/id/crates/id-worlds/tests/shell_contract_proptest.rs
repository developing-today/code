//! Property-based tests for `id_worlds::shell_contract`.

use id_worlds::shell_contract::{
    Conformance, Phase, SHELL_CONTRACT_JSON, SHELL_CONTRACT_VERSION, ShellContract, Side,
    check_transcript,
};
use proptest::prelude::*;
use serde_json::{Value, json};

fn arb_phase() -> impl Strategy<Value = Phase> {
    prop_oneof![
        Just(Phase::Opening),
        Just(Phase::Query),
        Just(Phase::Install),
        Just(Phase::Joined),
        Just(Phase::Closed),
    ]
}

fn arb_unknown_kind() -> impl Strategy<Value = String> {
    "unknown_[a-z0-9_]{1,16}"
}

proptest! {
    #[test]
    fn embedded_contract_matches_fresh_parse_and_rejects_unknown_frames(
        phase in arb_phase(),
        unknown_kind in arb_unknown_kind(),
        payload_num in any::<u64>(),
    ) {
        let embedded = ShellContract::embedded()
            .map_err(|e| TestCaseError::fail(format!("embedded() failed: {e}")))?;
        let parsed = ShellContract::parse(SHELL_CONTRACT_JSON)
            .map_err(|e| TestCaseError::fail(format!("parse() failed: {e}")))?;

        prop_assert_eq!(embedded.version, SHELL_CONTRACT_VERSION);
        prop_assert_eq!(embedded.name.as_str(), parsed.name.as_str());
        prop_assert_eq!(embedded.version, parsed.version);
        prop_assert_eq!(embedded.revision, parsed.revision);
        prop_assert_eq!(embedded.max_frame_bytes, parsed.max_frame_bytes);
        prop_assert_eq!(embedded.client_frames.len(), parsed.client_frames.len());
        prop_assert_eq!(embedded.server_frames.len(), parsed.server_frames.len());

        let unknown_frame = json!({ "type": unknown_kind, "n": payload_num });
        prop_assert!(embedded.check_client_frame(&unknown_frame, phase).is_err());
        prop_assert!(embedded.check_server_frame(&unknown_frame).is_err());

        let non_object = Value::from(payload_num);
        prop_assert!(embedded.check_client_frame(&non_object, phase).is_err());
        prop_assert!(embedded.check_server_frame(&non_object).is_err());
    }

    #[test]
    fn parse_rejects_duplicate_keys_and_malformed_json(
        k in "[a-z]{1,8}",
        v1 in any::<u32>(),
        v2 in any::<u32>(),
    ) {
        let dup = format!("{{\"{k}\": {v1}, \"{k}\": {v2}}}");
        prop_assert!(ShellContract::parse(&dup).is_err());
        prop_assert!(ShellContract::parse("not valid json {{{").is_err(), "expected parse error for malformed json");
    }

    #[test]
    fn conformance_tracks_indices_and_closes_on_pre_join_error(
        unknown_a in arb_unknown_kind(),
        unknown_b in arb_unknown_kind(),
        extra_client_frames in 1usize..=5,
    ) {
        let contract = ShellContract::embedded()
            .map_err(|e| TestCaseError::fail(format!("embedded() failed: {e}")))?;
        let mut conf = Conformance::new(contract);
        prop_assert_eq!(conf.phase(), Phase::Opening);

        conf.client(&json!({ "type": unknown_a }));
        prop_assert_eq!(conf.violations().len(), 1);
        prop_assert_eq!(conf.violations()[0].index, 0);
        prop_assert_eq!(conf.violations()[0].side, Side::Client);

        // Server error before join closes the session.
        conf.server(&json!({ "type": "error", "message": "denied" }));
        prop_assert_eq!(conf.phase(), Phase::Closed);

        let before = conf.violations().len();
        for _ in 0..extra_client_frames {
            conf.client(&json!({ "type": unknown_b }));
        }
        let violations = conf.finish();
        prop_assert_eq!(violations.len(), before.saturating_add(extra_client_frames));
        for pair in violations.windows(2) {
            prop_assert!(pair[0].index < pair[1].index);
        }
    }

    #[test]
    fn check_transcript_handles_blank_lines_and_rejects_bad_jsonl(
        blank_count in 0usize..=6,
        unknown_kind in arb_unknown_kind(),
    ) {
        let contract = ShellContract::embedded()
            .map_err(|e| TestCaseError::fail(format!("embedded() failed: {e}")))?;

        let blanks = "\n".repeat(blank_count);
        let empty_violations = check_transcript(contract, &blanks)
            .map_err(|e| TestCaseError::fail(format!("blank transcript failed: {e}")))?;
        prop_assert!(empty_violations.is_empty());

        let line = json!({ "from": "client", "frame": { "type": unknown_kind } }).to_string();
        let transcript = format!("{blanks}{line}\n{blanks}");
        let violations = check_transcript(contract, &transcript)
            .map_err(|e| TestCaseError::fail(format!("valid jsonl failed: {e}")))?;
        prop_assert_eq!(violations.len(), 1);
        prop_assert_eq!(violations[0].side, Side::Client);

        let dup_line = r#"{"from":"client","from":"server","frame":{"type":"x"}}"#;
        prop_assert!(check_transcript(contract, dup_line).is_err());
    }
}
