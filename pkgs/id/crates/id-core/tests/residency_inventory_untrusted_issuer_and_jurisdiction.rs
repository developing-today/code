#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::residency::{
    Decision, DenyReason, Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy, ResourceId,
    Scope,
};
use id_core::residency_inventory::{
    Inventory, ResourceKind, admit_work_submission, admit_world_create, admit_world_open,
    admit_world_restore,
};

struct StubVerifier {
    sig_ok: bool,
    revoked: bool,
}

impl EvidenceVerifier for StubVerifier {
    fn signature_valid(&self, _: &Evidence) -> bool {
        self.sig_ok
    }

    fn revoked(&self, _: &Evidence) -> bool {
        self.revoked
    }
}

const OK: StubVerifier = StubVerifier {
    sig_ok: true,
    revoked: false,
};
const NOW: u64 = 50;

fn base_policy() -> Policy {
    let mut p = Policy::new(["root".to_owned()]);
    for (plane, resources) in [
        (Plane::Storage, &["journal", "blobs", "backup"][..]),
        (Plane::Processing, &["host"][..]),
        (Plane::Metadata, &["telemetry"][..]),
    ] {
        p = p
            .allow(plane, &["eu"], resources)
            .trust_evidence_source(plane, "control-plane");
    }
    p
}

fn make_ev(plane: Plane, res: &str) -> Evidence {
    Evidence {
        issuer: "root".into(),
        resource: ResourceId(res.into()),
        plane,
        jurisdiction: Jurisdiction("eu".into()),
        source: "control-plane".into(),
        expires_at: 100,
        serial: "1".into(),
        signature: vec![],
    }
}

fn complete_inventory() -> Inventory {
    Inventory::new()
        .add_resource("journal", ResourceKind::Journal)
        .add_resource("blobs", ResourceKind::BlobStore)
        .add_resource("backup", ResourceKind::Backup)
        .add_resource("telemetry", ResourceKind::Telemetry)
        .add_resource("host", ResourceKind::ExecutionHost)
        .declare_absent(ResourceKind::Replica)
        .declare_absent(ResourceKind::Cache)
        .declare_absent(ResourceKind::Outbox)
        .add_evidence(make_ev(Plane::Storage, "journal"))
        .add_evidence(make_ev(Plane::Storage, "blobs"))
        .add_evidence(make_ev(Plane::Storage, "backup"))
        .add_evidence(make_ev(Plane::Metadata, "telemetry"))
        .add_evidence(make_ev(Plane::Processing, "host"))
}

#[test]
fn untrusted_issuer_and_wrong_jurisdiction_deny_admission() {
    let scope = Scope::Scoped(base_policy());

    let mut untrusted_ev = make_ev(Plane::Processing, "host");
    untrusted_ev.issuer = "rogue-ca".into();
    let inv_untrusted = complete_inventory().add_evidence(untrusted_ev);
    match admit_world_create(&inv_untrusted, &scope, NOW, &OK) {
        Decision::Deny(reasons) => {
            assert!(reasons.contains(&DenyReason::UntrustedIssuer(Plane::Processing)));
        }
        Decision::Allow => panic!("expected UntrustedIssuer denial"),
    }

    let mut wrong_jur = make_ev(Plane::Storage, "blobs");
    wrong_jur.jurisdiction = Jurisdiction("us".into());
    let inv_jur = complete_inventory().add_evidence(wrong_jur);
    match admit_world_create(&inv_jur, &scope, NOW, &OK) {
        Decision::Deny(reasons) => {
            assert!(reasons.contains(&DenyReason::OutOfPolicy(Plane::Storage)));
        }
        Decision::Allow => panic!("expected OutOfPolicy denial"),
    }
}
