#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived test tables for `id_core::residency_inventory`.
//!
//! Covers `ResourceKind::ALL` and plane mapping, `Inventory` completeness and
//! conflict rules, `Scope::Unscoped` passthrough, and scoped admission via
//! `admit_world_create`, `admit_world_open`, `admit_world_restore`, and
//! `admit_work_submission`.

use id_core::residency::{
    Decision, DenyReason, Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy, ResourceId,
    Scope,
};
use id_core::residency_inventory::{
    Inventory, ResourceKind, admit_work_submission, admit_world_create, admit_world_open,
    admit_world_restore,
};

struct FixedVerifier {
    sig_ok: bool,
    revoked: bool,
}

impl EvidenceVerifier for FixedVerifier {
    fn signature_valid(&self, _: &Evidence) -> bool {
        self.sig_ok
    }

    fn revoked(&self, _: &Evidence) -> bool {
        self.revoked
    }
}

const VALID_VERIFIER: FixedVerifier = FixedVerifier {
    sig_ok: true,
    revoked: false,
};
const REVOKED_VERIFIER: FixedVerifier = FixedVerifier {
    sig_ok: true,
    revoked: true,
};
const NOW: u64 = 1_000;

fn eu_policy() -> Policy {
    Policy::new(["root-ca".to_owned()])
        .allow(
            Plane::Storage,
            &["eu"],
            &["journal-1", "blobs-1", "backup-1"],
        )
        .trust_evidence_source(Plane::Storage, "control-plane")
        .allow(Plane::Processing, &["eu"], &["host-1"])
        .trust_evidence_source(Plane::Processing, "control-plane")
        .allow(Plane::Metadata, &["eu"], &["telemetry-1"])
        .trust_evidence_source(Plane::Metadata, "control-plane")
}

fn evidence(plane: Plane, resource: &str, expires_at: u64) -> Evidence {
    Evidence {
        issuer: "root-ca".to_owned(),
        resource: ResourceId(resource.to_owned()),
        plane,
        jurisdiction: Jurisdiction("eu".to_owned()),
        source: "control-plane".to_owned(),
        expires_at,
        serial: format!("ser-{resource}"),
        signature: vec![1, 2, 3],
    }
}

fn complete_inventory() -> Inventory {
    Inventory::new()
        .add_resource("journal-1", ResourceKind::Journal)
        .add_resource("blobs-1", ResourceKind::BlobStore)
        .add_resource("backup-1", ResourceKind::Backup)
        .add_resource("telemetry-1", ResourceKind::Telemetry)
        .add_resource("host-1", ResourceKind::ExecutionHost)
        .declare_absent(ResourceKind::Replica)
        .declare_absent(ResourceKind::Cache)
        .declare_absent(ResourceKind::Outbox)
        .add_evidence(evidence(Plane::Storage, "journal-1", NOW + 500))
        .add_evidence(evidence(Plane::Storage, "blobs-1", NOW + 500))
        .add_evidence(evidence(Plane::Storage, "backup-1", NOW + 500))
        .add_evidence(evidence(Plane::Metadata, "telemetry-1", NOW + 500))
        .add_evidence(evidence(Plane::Processing, "host-1", NOW + 500))
}

#[test]
fn table_resource_kind_plane_mapping() {
    assert_eq!(ResourceKind::ALL.len(), 8);

    let cases = [
        (ResourceKind::Journal, Plane::Storage),
        (ResourceKind::BlobStore, Plane::Storage),
        (ResourceKind::Replica, Plane::Storage),
        (ResourceKind::Backup, Plane::Storage),
        (ResourceKind::Cache, Plane::Storage),
        (ResourceKind::Outbox, Plane::Storage),
        (ResourceKind::Telemetry, Plane::Metadata),
        (ResourceKind::ExecutionHost, Plane::Processing),
    ];

    for (kind, expected_plane) in cases {
        assert_eq!(kind.plane(), expected_plane, "plane mismatch for {kind:?}");
        assert!(ResourceKind::ALL.contains(&kind));
    }
}

#[test]
fn table_unscoped_always_allows_even_empty_inventory() {
    let empty = Inventory::new();
    let host = ResourceId("unlisted-host".to_owned());
    assert_eq!(
        admit_world_create(&empty, &Scope::Unscoped, NOW, &REVOKED_VERIFIER),
        Decision::Allow
    );
    assert_eq!(
        admit_world_open(&empty, &Scope::Unscoped, NOW, &REVOKED_VERIFIER),
        Decision::Allow
    );
    assert_eq!(
        admit_world_restore(&empty, &Scope::Unscoped, NOW, &REVOKED_VERIFIER),
        Decision::Allow
    );
    assert_eq!(
        admit_work_submission(&empty, &Scope::Unscoped, &host, NOW, &REVOKED_VERIFIER),
        Decision::Allow
    );
}

#[test]
fn table_scoped_world_lifecycle_admission_rules() {
    let scope = Scope::Scoped(eu_policy());
    let complete = complete_inventory();

    // Complete inventory with valid evidence admits create, open, and restore.
    assert_eq!(
        admit_world_create(&complete, &scope, NOW, &VALID_VERIFIER),
        Decision::Allow
    );
    assert_eq!(
        admit_world_open(&complete, &scope, NOW, &VALID_VERIFIER),
        Decision::Allow
    );
    assert_eq!(
        admit_world_restore(&complete, &scope, NOW, &VALID_VERIFIER),
        Decision::Allow
    );

    // Missing declaration (e.g., Outbox neither recorded nor declared absent) denies with PlaneUnknown(Storage).
    let mut missing_outbox = complete.clone();
    missing_outbox.declared_absent.remove(&ResourceKind::Outbox);
    match admit_world_create(&missing_outbox, &scope, NOW, &VALID_VERIFIER) {
        Decision::Deny(reasons) => {
            assert!(reasons.contains(&DenyReason::PlaneUnknown(Plane::Storage)));
        }
        Decision::Allow => panic!("missing Outbox declaration must deny"),
    }

    // Conflict: Backup both recorded and declared absent denies with OutOfPolicy(Storage).
    let conflicting = complete.clone().declare_absent(ResourceKind::Backup);
    match admit_world_open(&conflicting, &scope, NOW, &VALID_VERIFIER) {
        Decision::Deny(reasons) => {
            assert!(reasons.contains(&DenyReason::OutOfPolicy(Plane::Storage)));
        }
        Decision::Allow => panic!("present+absent conflict must deny"),
    }

    // Expired backup evidence denies restore.
    let expired_backup = complete
        .clone()
        .add_evidence(evidence(Plane::Storage, "backup-1", NOW));
    assert!(matches!(
        admit_world_restore(&expired_backup, &scope, NOW, &VALID_VERIFIER),
        Decision::Deny(_)
    ));

    // Revoked evidence denies admission.
    assert!(matches!(
        admit_world_create(&complete, &scope, NOW, &REVOKED_VERIFIER),
        Decision::Deny(_)
    ));
}

#[test]
fn table_scoped_work_submission_requires_recorded_execution_host_and_journal() {
    let scope = Scope::Scoped(eu_policy());
    let complete = complete_inventory();

    // Recorded ExecutionHost + valid Journal allows work submission.
    assert_eq!(
        admit_work_submission(
            &complete,
            &scope,
            &ResourceId("host-1".to_owned()),
            NOW,
            &VALID_VERIFIER,
        ),
        Decision::Allow
    );

    // Unlisted host denies with PlaneUnknown(Processing).
    match admit_work_submission(
        &complete,
        &scope,
        &ResourceId("unknown-host".to_owned()),
        NOW,
        &VALID_VERIFIER,
    ) {
        Decision::Deny(reasons) => {
            assert!(reasons.contains(&DenyReason::PlaneUnknown(Plane::Processing)));
        }
        Decision::Allow => panic!("unlisted execution host must deny"),
    }

    // Naming a non-ExecutionHost resource (e.g. journal-1) as the host denies.
    match admit_work_submission(
        &complete,
        &scope,
        &ResourceId("journal-1".to_owned()),
        NOW,
        &VALID_VERIFIER,
    ) {
        Decision::Deny(reasons) => {
            assert!(reasons.contains(&DenyReason::PlaneUnknown(Plane::Processing)));
        }
        Decision::Allow => panic!("non-ExecutionHost resource must deny"),
    }
}
