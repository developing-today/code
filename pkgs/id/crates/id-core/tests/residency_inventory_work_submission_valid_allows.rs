//! Integration oracle verifying that `admit_work_submission` allows when
//! the target `ExecutionHost` and `Journal` both carry valid evidence.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::residency::{
    Decision, Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy, ResourceId, Scope,
};
use id_core::residency_inventory::{Inventory, ResourceKind, admit_work_submission};

struct TestVerifier {
    sig_ok: bool,
    revoked: bool,
}

impl EvidenceVerifier for TestVerifier {
    fn signature_valid(&self, _: &Evidence) -> bool {
        self.sig_ok
    }

    fn revoked(&self, _: &Evidence) -> bool {
        self.revoked
    }
}

const OK: TestVerifier = TestVerifier {
    sig_ok: true,
    revoked: false,
};
const NOW: u64 = 50;

fn sample_policy() -> Policy {
    let mut p = Policy::new([String::from("root")]);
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

fn sample_evidence(plane: Plane, res: &str, expires_at: u64) -> Evidence {
    Evidence {
        issuer: String::from("root"),
        resource: ResourceId(String::from(res)),
        plane,
        jurisdiction: Jurisdiction(String::from("eu")),
        source: String::from("control-plane"),
        expires_at,
        serial: String::from("1"),
        signature: Vec::new(),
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
        .add_evidence(sample_evidence(Plane::Storage, "journal", 100))
        .add_evidence(sample_evidence(Plane::Storage, "blobs", 100))
        .add_evidence(sample_evidence(Plane::Storage, "backup", 100))
        .add_evidence(sample_evidence(Plane::Metadata, "telemetry", 100))
        .add_evidence(sample_evidence(Plane::Processing, "host", 100))
}

#[test]
fn work_submission_allows_when_host_and_journal_are_verified() {
    let inv = complete_inventory();
    let scope = Scope::Scoped(sample_policy());
    let host = ResourceId(String::from("host"));
    assert_eq!(
        admit_work_submission(&inv, &scope, &host, NOW, &OK),
        Decision::Allow
    );
}
