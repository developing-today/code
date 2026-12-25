#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use id_cli::boundary_evidence::AppEvidenceVerifier;
use id_cli::boundary_gate::ServerBoundaryGate;
use id_cli::server_config::Boundaries;
use id_core::residency::EvidenceVerifier;

#[test]
fn server_boundary_gate_constructs_with_and_without_hop_evidence() {
    let verifier: Arc<dyn EvidenceVerifier + Send + Sync> =
        Arc::new(AppEvidenceVerifier::new(|| 1_700_000_000));
    let gate_no_hop = ServerBoundaryGate::without_hop_evidence(
        Boundaries::default(),
        "srv-main".to_owned(),
        Some("world-alpha".to_owned()),
        Arc::clone(&verifier),
    );
    let dbg = format!("{gate_no_hop:?}");
    assert!(dbg.contains("srv-main"));

    let gate_custom = ServerBoundaryGate::new(
        Boundaries::default(),
        "srv-edge".to_owned(),
        None,
        verifier,
        Arc::new(|_| Vec::new()),
    );
    assert!(format!("{gate_custom:?}").contains("srv-edge"));
}
