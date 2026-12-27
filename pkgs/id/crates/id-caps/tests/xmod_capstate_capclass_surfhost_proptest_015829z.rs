//! Cross-module property-based tests for `cap_state`, `cap_class`, and
//! `surface_host` (run `2026-12-25T01:58:29Z`, `Refs #4403`, `Refs #25105`).

use std::collections::BTreeMap;

use id_caps::agent_delegation::AgentId;
use id_caps::cap_class::{CAP_CLASSES, UNKNOWN_CAP_CLASS, cap_class, resolve_cap_class};
use id_caps::cap_state::{
    CAP_STATE_KIND, CAP_STATE_VERSION, CapStateError, CapStateEvent, CapStateOptional,
};
use id_caps::role_config::RoleRegistry;
use id_caps::surface_host::SurfaceHost;
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, DocumentPermissions, EditOp, SurfaceActor, WorkSurfaces,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn cap_state_event_json_round_trip_and_version_kind_guards(
        hash_hex in "[0-9a-f]{16,64}",
        cap_name in "[a-z]{2,8}\\.[a-z]{2,8}",
        opt_id in "opt_[a-z0-9]{1,8}",
        opt_granted in any::<bool>(),
        bad_version in 2u32..100u32,
    ) {
        let mut granted = BTreeMap::new();
        granted.insert(cap_name.clone(), BTreeMap::new());
        let mut optional = BTreeMap::new();
        optional.insert(
            opt_id.clone(),
            CapStateOptional {
                granted: opt_granted,
                reason: None,
                // Current contract (cap_state.rs `from_json`): a granted
                // optional clause must not carry a reason or degrade note,
                // so the note is present only on the ungranted form.
                degrade_note: if opt_granted {
                    None
                } else {
                    Some("graceful".to_string())
                },
            },
        );
        let event = CapStateEvent {
            agreement_hash: hash_hex,
            granted,
            kind: CAP_STATE_KIND.to_string(),
            optional,
            version: CAP_STATE_VERSION,
        };

        let encoded = event.to_json();
        prop_assert!(encoded.is_ok());
        if let Ok(json_text) = encoded {
            let decoded = CapStateEvent::from_json(&json_text);
            prop_assert!(decoded.is_ok());
            if let Ok(round) = decoded {
                prop_assert_eq!(&round, &event);
                prop_assert!(round.cap_granted(&cap_name));
                prop_assert_eq!(round.optional_granted(&opt_id), opt_granted);
                prop_assert_eq!(round.granted_count(), 1);
                prop_assert_eq!(round.optional_count(), 1);
            }
        }

        // Wrong kind is refused.
        let mut wrong_kind = event.clone();
        wrong_kind.kind = "not_cap_state".to_string();
        if let Ok(bad_json) = wrong_kind.to_json() {
            prop_assert!(matches!(
                CapStateEvent::from_json(&bad_json),
                Err(CapStateError::WrongKind(_))
            ));
        }

        // Unsupported version is refused.
        let mut wrong_ver = event;
        wrong_ver.version = bad_version;
        if let Ok(bad_json) = wrong_ver.to_json() {
            prop_assert!(matches!(
                CapStateEvent::from_json(&bad_json),
                Err(CapStateError::UnsupportedVersion(v)) if v == bad_version
            ));
        }
    }

    #[test]
    fn cap_class_table_lookup_and_fail_closed_resolution(
        idx in 0usize..CAP_CLASSES.len(),
        unknown in "unknown\\.[a-z0-9_]{3,12}",
    ) {
        let entry = &CAP_CLASSES[idx];
        let looked = cap_class(entry.id);
        prop_assert_eq!(looked.map(|c| c.id), Some(entry.id));
        prop_assert_eq!(resolve_cap_class(entry.id).id, entry.id);

        prop_assert!(cap_class(&unknown).is_none());
        prop_assert_eq!(resolve_cap_class(&unknown).id, UNKNOWN_CAP_CLASS.id);
    }

    #[test]
    fn surface_host_edit_with_retry_advances_revision_or_abandons(
        doc_name in "doc_[a-z0-9]{1,8}",
        body_text in "[a-zA-Z0-9 ]{1,32}",
        abandon in any::<bool>(),
        now in 1_800_000_000u64..1_900_000_000u64,
    ) {
        let world = "studio";
        let mut registry = RoleRegistry::new(world);
        registry.install_starters("owner", now);
        let agent = AgentId([7u8; 32]);
        let _ = registry.grant("participant", agent, "owner", now);

        let owner = SurfaceActor::owner("owner");
        let editor = SurfaceActor::agent(agent, "participant");

        let mut surfaces = WorkSurfaces::new(world);
        let def = DocumentDefinition {
            name: doc_name.clone(),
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
        prop_assert!(surfaces.define_document(&owner, def, now).is_ok());

        let host = SurfaceHost::new(surfaces);
        let outcome = host.edit_with_retry(&registry, &editor, &doc_name, 3, now + 1, |_view, _| {
            if abandon {
                None
            } else {
                Some(EditOp::Append {
                    text: body_text.clone(),
                })
            }
        });
        prop_assert!(outcome.is_ok());
        if let Ok(res) = outcome {
            prop_assert_eq!(res.is_abandoned(), abandon);
            prop_assert_eq!(res.is_edited(), !abandon);
            prop_assert_eq!(res.rejections(), 0);
            prop_assert!(!res.had_conflicts());
            if !abandon {
                prop_assert!(res.revision().is_some());
            }
        }
    }
}
