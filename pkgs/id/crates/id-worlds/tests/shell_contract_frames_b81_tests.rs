#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::shell_contract::{
    Conformance, Phase, SHELL_CONTRACT_JSON, SHELL_CONTRACT_VERSION, ShellContract,
};

#[test]
fn embedded_shell_contract_parses_and_checks_unknown_frames() {
    assert_eq!(SHELL_CONTRACT_VERSION, 1);
    assert!(!SHELL_CONTRACT_JSON.is_empty());

    let contract = ShellContract::embedded().unwrap();
    let reparsed = ShellContract::parse(SHELL_CONTRACT_JSON).unwrap();
    assert_eq!(contract.version, reparsed.version);

    let bad_client = serde_json::json!({"type": "totally_unknown_frame"});
    assert!(
        contract
            .check_client_frame(&bad_client, Phase::Opening)
            .is_err()
    );

    let mut conf = Conformance::new(contract);
    assert_eq!(conf.phase(), Phase::Opening);
    conf.client(&bad_client);
    assert!(!conf.violations().is_empty());
    assert!(!conf.finish().is_empty());
}
