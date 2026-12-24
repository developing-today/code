#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use id_cli::boundary_evidence::AppEvidenceVerifier;
use id_cli::server_config::{Boundaries, ScopesInPlay, ServerConfig};
use id_core::boundary::CapabilityKind;
use id_core::residency::EvidenceVerifier;

#[test]
fn default_boundaries_have_no_trust_roots_and_no_declarations() {
    let b = Boundaries::default();
    assert!(b.trust_roots().is_empty());
    let _policy = b.policy();
}

#[test]
fn boundaries_inputs_resolves_for_server_scope() {
    let b = Boundaries::default();
    let scopes = ScopesInPlay {
        server: "node-1",
        world: None,
        account: None,
    };
    let verifier: Arc<dyn EvidenceVerifier + Send + Sync> =
        Arc::new(AppEvidenceVerifier::new(|| 1_700_000_000));
    let inputs = b
        .inputs(CapabilityKind::Residency, scopes, verifier)
        .unwrap();
    assert_eq!(inputs.version, 0);
}

#[test]
fn empty_server_config_exposes_default_boundaries() {
    let cfg = ServerConfig::parse("").unwrap();
    assert!(cfg.boundaries().trust_roots().is_empty());
    assert!(cfg.users().is_empty());
    assert!(cfg.groups().is_empty());
}
