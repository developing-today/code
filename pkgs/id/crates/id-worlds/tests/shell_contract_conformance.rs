#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::shell_contract::{
    Conformance, Phase, SHELL_CONTRACT_VERSION, ShellContract, check_transcript,
};
use serde_json::json;

#[test]
fn embedded_shell_contract_validates_frames_and_detects_violations() {
    let contract = ShellContract::embedded().unwrap();
    assert_eq!(contract.version, SHELL_CONTRACT_VERSION);
    assert!(!contract.client_frames.is_empty());
    assert!(!contract.server_frames.is_empty());

    let mut conf = Conformance::new(contract);
    assert_eq!(conf.phase(), Phase::Opening);

    conf.client(&json!({ "type": "nonexistent_frame_kind" }));
    assert!(!conf.violations().is_empty());
    assert_eq!(conf.finish().len(), 1);

    let empty = check_transcript(contract, "").unwrap();
    assert!(empty.is_empty());
}
