//! Cross-module property-based tests for `ceiling_audit`, `creation_cap`,
//! and `surface_host` (`20261224-155528z`, Refs #4403, Refs #25105).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::agent_delegation::AgentId;
use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_default_registry, audit_default_registry_with_purity_ceiling,
};
use id_caps::creation_cap::{
    Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant, CreationLedger,
    CreationRequest, CreationRights, IssueError, Namespace, ObjectKind, SourceEvent,
};
use id_caps::role_config::RoleRegistry;
use id_caps::surface_host::SurfaceHost;
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, DocumentPermissions, EditOp, SurfaceActor, SurfaceId,
    WorkSurfaces,
};
use id_caps::world_caps::PurityLevel;
use proptest::prelude::*;

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::L1Pure),
        Just(PurityLevel::L2ReproducibleWithDeps),
        Just(PurityLevel::L3JournalPure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
        Just(PurityLevel::L6GathererPipeline),
        Just(PurityLevel::UnscopedImpure),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_ceiling_audit_purity_antitonicity_and_unscoped_invariant(
        a in arb_purity_level(),
        b in arb_purity_level(),
    ) {
        let (low, high) = if a <= b { (a, b) } else { (b, a) };
        let base = audit_default_registry();
        let audit_low = audit_default_registry_with_purity_ceiling(low);
        let audit_high = audit_default_registry_with_purity_ceiling(high);

        prop_assert_eq!(&audit_low.entries, &base.entries);
        prop_assert_eq!(&audit_high.entries, &base.entries);
        prop_assert!(audit_high.purity_findings().count() <= audit_low.purity_findings().count());

        for finding in audit_low.purity_findings() {
            prop_assert!(finding.is_purity_finding());
            if let CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { min_level, .. } = finding {
                prop_assert!(*min_level > low);
            }
        }

        let expected_unscoped = base
            .in_default_ceiling()
            .filter(|e| e.min_purity_level == PurityLevel::UnscopedImpure)
            .count();
        let actual_unscoped = audit_high
            .purity_findings()
            .filter(|f| matches!(f, CeilingAuditFinding::UnscopedImpureInDefaultCeiling { .. }))
            .count();
        prop_assert_eq!(actual_unscoped, expected_unscoped);
    }

    #[test]
    fn prop_creation_cap_attenuation_quota_and_denial_isolation(
        quota in 1u64..=12u64,
        nonce_a in any::<u64>(),
        nonce_b in any::<u64>(),
        now in 1_000u64..5_000u64,
    ) {
        let Ok(ns_ok) = Namespace::new("gemini/captures") else {
            prop_assert!(false, "valid namespace failed");
            return Ok(());
        };
        let Ok(ns_other) = Namespace::new("gemini/other") else {
            prop_assert!(false, "valid namespace failed");
            return Ok(());
        };
        let Ok(k_cap) = ObjectKind::new("capsule") else {
            prop_assert!(false, "valid kind failed");
            return Ok(());
        };
        let Ok(k_rep) = ObjectKind::new("reply") else {
            prop_assert!(false, "valid kind failed");
            return Ok(());
        };

        let grant = CreationGrant {
            holder: "curator-app".to_owned(),
            namespace: ns_ok.clone(),
            kinds: BTreeSet::from([k_cap.clone(), k_rep.clone()]),
            rights: CreationRights::ALL,
            quota,
            expires_at: now + 1_000,
            nonce: nonce_a,
        };
        let issued = CreationCap::issue(grant.clone());
        prop_assert!(issued.is_ok());
        let Ok(cap) = issued else {
            return Ok(());
        };

        if nonce_a != nonce_b {
            let other = CreationCap::issue(CreationGrant {
                nonce: nonce_b,
                ..grant.clone()
            });
            if let Ok(cap_b) = other {
                prop_assert_ne!(cap.grant, cap_b.grant);
            }
        }

        // Empty holder fails closed.
        let mut bad = grant;
        bad.holder.clear();
        prop_assert_eq!(CreationCap::issue(bad), Err(IssueError::EmptyHolder));

        // Attenuate to OBJECTS only and verify denials do not consume quota.
        let att_res = cap.attenuate(&Attenuation {
            rights: Some(CreationRights::OBJECTS),
            ..Attenuation::default()
        });
        prop_assert!(att_res.is_ok());
        let Ok(objects_only) = att_res else {
            return Ok(());
        };

        let mut ledger = CreationLedger::new();
        let src = SourceEvent::Fetch {
            url: "gemini://example.org/".to_owned(),
            capture: [7u8; 32],
        };
        let wrong_ns = ledger.authorize(
            &objects_only,
            &CreationRequest {
                namespace: ns_other,
                kind: k_cap.clone(),
                act: CreationAct::Object,
                source: src.clone(),
            },
            now,
        );
        prop_assert!(matches!(wrong_ns, Err(CreationDenial::WrongNamespace { .. })), "expected Err");

        let wrong_act = ledger.authorize(
            &objects_only,
            &CreationRequest {
                namespace: ns_ok.clone(),
                kind: k_cap.clone(),
                act: CreationAct::Link,
                source: src.clone(),
            },
            now,
        );
        prop_assert_eq!(wrong_act, Err(CreationDenial::ActNotGranted(CreationAct::Link)));
        prop_assert_eq!(ledger.used(&objects_only.grant), 0);

        let ok = ledger.authorize(
            &objects_only,
            &CreationRequest {
                namespace: ns_ok,
                kind: k_cap,
                act: CreationAct::Object,
                source: src,
            },
            now,
        );
        prop_assert!(ok.is_ok());
        prop_assert_eq!(ledger.used(&objects_only.grant), 1);
    }

    #[test]
    fn prop_surface_host_serializes_monotonic_document_revisions(
        edits in prop::collection::vec("[a-z0-9_-]{1,16}", 1..=6),
    ) {
        let t0 = 1_800_000_000u64;
        let owner = SurfaceActor::owner("owner");
        let agent = AgentId([1u8; 32]);
        let editor = SurfaceActor::agent(agent, "participant");

        let mut reg = RoleRegistry::new("prop-world");
        reg.install_starters("owner", t0);
        let granted = reg.grant("participant", agent, "owner", t0);
        prop_assert!(granted.decision.is_ok());

        let mut surfaces = WorkSurfaces::new("prop-world");
        let def = DocumentDefinition {
            name: "plan".to_owned(),
            conflict_model: ConflictModel::LastWriterWins,
            roles: BTreeMap::from([(
                "participant".to_owned(),
                DocumentPermissions {
                    read: true,
                    edit: true,
                    review: true,
                },
            )]),
        };
        prop_assert!(surfaces.define_document(&owner, def, t0).is_ok());

        let host = SurfaceHost::new(surfaces);
        prop_assert!(host.serializes());
        let id = SurfaceId::Document("plan".to_owned());

        for (idx, text) in edits.iter().enumerate() {
            let expected_rev = idx as u64;
            let now = t0 + expected_rev + 1;
            let written = host.write(&editor, &id, now, |s| {
                s.edit_document(
                    &reg,
                    &editor,
                    "plan",
                    EditOp::Replace {
                        text: text.clone(),
                    },
                    expected_rev,
                    now,
                )
            });
            prop_assert!(written.is_ok());
        }
    }
}
