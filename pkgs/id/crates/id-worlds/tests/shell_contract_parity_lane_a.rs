//! Standalone cross-platform shell contract parity and phase-transition tests (Lane A).

use id_worlds::shell_contract::{
    Conformance, Phase, SHELL_CONTRACT_VERSION, ShellContract, Side, check_transcript,
};
use serde_json::json;

#[test]
fn embedded_contract_exposes_v1_metadata_and_redacted_seed() -> Result<(), String> {
    let contract = ShellContract::embedded()?;
    assert_eq!(contract.name, "id-shell");
    assert_eq!(contract.version, SHELL_CONTRACT_VERSION);
    assert!(contract.revision >= 1);
    assert!(contract.max_frame_bytes > 0);
    assert!(
        contract.redacted_keys.iter().any(|key| key == "seed"),
        "expected 'seed' in redacted_keys"
    );
    assert!(contract.client_frames.contains_key("join"));
    assert!(contract.client_frames.contains_key("install_begin"));
    assert!(contract.client_frames.contains_key("install_end"));
    assert!(contract.server_frames.contains_key("error"));
    Ok(())
}

#[test]
fn joined_install_upload_returns_to_joined_on_end_and_error() -> Result<(), String> {
    let contract = ShellContract::embedded()?;
    let mut conf = Conformance::new(contract);
    assert_eq!(conf.phase(), Phase::Opening);

    conf.client(&json!({
        "type": "join",
        "capability": "cap-demo-token"
    }));
    assert_eq!(conf.phase(), Phase::Joined);
    assert!(conf.violations().is_empty());

    conf.client(&json!({
        "type": "install_begin",
        "total_bytes": 1024_u64,
        "seed": 42_u64
    }));
    assert_eq!(conf.phase(), Phase::Install);

    conf.client(&json!({ "type": "install_end" }));
    assert_eq!(conf.phase(), Phase::Joined);
    assert!(conf.violations().is_empty());

    // A host error during a joined upload returns to Joined rather than closing.
    conf.client(&json!({
        "type": "install_begin",
        "total_bytes": 512_u64,
        "seed": 7_u64
    }));
    assert_eq!(conf.phase(), Phase::Install);

    conf.server(&json!({
        "type": "error",
        "message": "module rejected"
    }));
    assert_eq!(conf.phase(), Phase::Joined);
    assert!(conf.finish().is_empty());
    Ok(())
}

#[test]
fn pre_join_install_closes_session_and_rejects_trailing_client_frames() -> Result<(), String> {
    let contract = ShellContract::embedded()?;
    let mut conf = Conformance::new(contract);

    conf.client(&json!({
        "type": "install_begin",
        "total_bytes": 256_u64,
        "seed": 1_u64
    }));
    assert_eq!(conf.phase(), Phase::Install);

    conf.client(&json!({ "type": "install_end" }));
    assert_eq!(conf.phase(), Phase::Closed);
    assert!(conf.violations().is_empty());

    conf.client(&json!({
        "type": "join",
        "capability": "cap-after-close"
    }));
    let violations = conf.finish();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].side, Side::Client);
    assert_eq!(violations[0].index, 2);
    Ok(())
}

#[test]
fn pre_join_server_error_closes_session() -> Result<(), String> {
    let contract = ShellContract::embedded()?;
    let mut conf = Conformance::new(contract);

    conf.server(&json!({
        "type": "error",
        "message": "unauthorized"
    }));
    assert_eq!(conf.phase(), Phase::Closed);

    conf.client(&json!({
        "type": "join",
        "capability": "cap-too-late"
    }));
    let violations = conf.finish();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].side, Side::Client);
    Ok(())
}

#[test]
fn check_transcript_validates_jsonl_and_rejects_duplicate_keys() -> Result<(), String> {
    let contract = ShellContract::embedded()?;
    let valid = concat!(
        r#"{"from":"client","frame":{"type":"join","capability":"cap-1"}}"#,
        "

",
        r#"{"from":"server","frame":{"type":"error","message":"soft warning"}}"#,
        "
"
    );
    let violations = check_transcript(contract, valid).map_err(|err| err.to_string())?;
    assert!(violations.is_empty());

    let dup_keys =
        r#"{"from":"client","from":"server","frame":{"type":"join","capability":"cap-1"}}"#;
    let err = check_transcript(contract, dup_keys);
    assert!(err.is_err(), "duplicate JSON keys in transcript must fail");
    Ok(())
}
