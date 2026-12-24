//! Property-based tests for `constitution`, `embed_coupling`, and `work_surfaces`.
//!
//! Producer batch `20261223-150625z` (Refs #4403, Refs #25105).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::composition_purity::CapabilityProfile;
use id_caps::constitution::{
    Authority, Charter, ConstitutionError, MAX_APPEAL_LEVELS, MAX_PERIOD_MS,
    MAX_PRE_APPROVAL_REVIEWERS, Outcome, Power, Proposal, Tally, Threshold, ratify,
};
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedKind, EmbedRefusal, evaluate_embed,
    unannotated_names,
};
use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::{
    BoardDefinition, ConflictModel, DocumentDefinition, DocumentPermissions, EditOp, ItemDraft,
    MAX_TITLE_BYTES, Priority, SurfaceActor, WorkSurfaces,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn cap_profile(names: &[&str]) -> CapabilityProfile {
    let set: BTreeSet<String> = names.iter().map(|n| (*n).to_owned()).collect();
    CapabilityProfile::from_names(&PROVIDER_REGISTRY, &set)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn constitution_threshold_monotonicity_and_ratify_authority_precedence(
        eligible in 0u64..1000u64,
        approve in 0u64..1000u64,
        reject in 0u64..1000u64,
        quorum in 1u8..=100u8,
        approve_pct in 51u8..=100u8,
        power_idx in 0usize..Power::ALL.len(),
        now_ms in 0u64..MAX_PERIOD_MS,
    ) {
        let threshold = Threshold {
            quorum_percent: quorum,
            approve_percent: approve_pct,
        };
        let tally = Tally {
            eligible,
            approve,
            reject,
        };
        let met = threshold.met_by(tally);
        if eligible == 0 || approve.saturating_add(reject) > eligible {
            prop_assert!(!met);
        }
        if met && approve.saturating_add(reject) < eligible {
            let stronger = Tally {
                eligible,
                approve: approve + 1,
                reject,
            };
            prop_assert!(threshold.met_by(stronger));
        }

        let charter = Charter::default();
        prop_assert!(charter.validate().is_ok());

        let mut weak = charter.clone();
        weak.ordinary = Threshold {
            quorum_percent: 60,
            approve_percent: 70,
        };
        weak.amendment = Threshold {
            quorum_percent: 50,
            approve_percent: 67,
        };
        prop_assert_eq!(weak.validate(), Err(ConstitutionError::WeakAmendment));

        let mut bad_levels = charter.clone();
        bad_levels.appeal_levels = MAX_APPEAL_LEVELS + 1;
        prop_assert_eq!(bad_levels.validate(), Err(ConstitutionError::BadAppealLevels));

        let mut bad_reviewers = charter.clone();
        bad_reviewers.pre_approval_reviewers = MAX_PRE_APPROVAL_REVIEWERS + 1;
        prop_assert_eq!(bad_reviewers.validate(), Err(ConstitutionError::BadReviewerCount));

        let power = Power::ALL[power_idx];
        let amended = if power == Power::AmendCharter {
            Some(charter.clone())
        } else {
            None
        };
        let proposal = Proposal {
            power,
            opened_at_ms: 1_000,
            amended,
        };
        let decision = ratify(&charter, &proposal, tally, now_ms);
        match power.authority() {
            Authority::Invariant => prop_assert_eq!(decision, Ok(Outcome::Forbidden)),
            Authority::HostOperator => prop_assert_eq!(decision, Ok(Outcome::HostOnly)),
            Authority::WorldAdmin | Authority::Community => {
                if now_ms < 1_000u64.saturating_add(charter.notice_ms) {
                    prop_assert_eq!(
                        decision,
                        Ok(Outcome::NoticePending {
                            until_ms: 1_000u64.saturating_add(charter.notice_ms),
                        })
                    );
                }
            }
        }

        let mismatched = Proposal {
            power,
            opened_at_ms: 1_000,
            amended: if power == Power::AmendCharter {
                None
            } else {
                Some(charter.clone())
            },
        };
        prop_assert_eq!(
            ratify(&charter, &mismatched, tally, now_ms),
            Err(ConstitutionError::AmendmentMismatch)
        );
    }

    #[test]
    fn embed_coupling_disclosure_exfiltration_and_waiver_invariants(
        dir_idx in 0u8..3u8,
        coupled in any::<bool>(),
        host_certified in any::<bool>(),
        waive_unknown in any::<bool>(),
    ) {
        let direction = match dir_idx {
            0 => CouplingDirection::HostToChild,
            1 => CouplingDirection::ChildToHost,
            _ => CouplingDirection::Both,
        };
        prop_assert_eq!(
            direction.carries_host_data(),
            matches!(direction, CouplingDirection::HostToChild | CouplingDirection::Both)
        );

        let mut host = cap_profile(&["layout.self", "embed.slot"]);
        host.certified = host_certified;
        let child = cap_profile(&["http.fetch", "Ui"]);
        let channels = if coupled {
            vec![EmbedChannel::new("props.selection", direction)]
        } else {
            vec![]
        };

        let eval = evaluate_embed(&host, &child, &channels, &BTreeSet::new(), &PROVIDER_REGISTRY);
        if coupled {
            prop_assert_eq!(eval.kind, EmbedKind::DataCoupled);
            prop_assert!(matches!(eval.disclosure, EmbedDisclosure::Union { .. }), "expected Union");
            prop_assert_eq!(
                !eval.exfiltration_warnings.is_empty(),
                direction.carries_host_data()
            );
            // The reducer level is the join of the disclosed levels
            // when the host scan is certified (here L5FetchImpure from
            // the child's http.fetch); an uncertified host fails closed
            // to the lattice top, UnscopedImpure.
            prop_assert_eq!(
                eval.host_reducer_level,
                if host_certified {
                    PurityLevel::L5FetchImpure
                } else {
                    PurityLevel::UnscopedImpure
                }
            );
        } else {
            prop_assert_eq!(eval.kind, EmbedKind::ViewportOnly);
            prop_assert!(matches!(eval.disclosure, EmbedDisclosure::Separate { .. }), "expected Separate");
            prop_assert!(eval.exfiltration_warnings.is_empty());
        }

        if host_certified {
            prop_assert!(eval.admitted());
        } else {
            prop_assert!(!eval.admitted());
            prop_assert!(eval.refusals.contains(&EmbedRefusal::UncertifiedScan {
                side: "host".to_owned(),
            }), "condition must hold");
        }

        let unknown_child = cap_profile(&["custom.unannotated.cap"]);
        let unann = unannotated_names(&unknown_child, &PROVIDER_REGISTRY);
        prop_assert!(unann.contains("custom.unannotated.cap"));
        let mut waived = BTreeSet::new();
        if waive_unknown {
            waived.insert("custom.unannotated.cap".to_owned());
        }
        let cert_host = cap_profile(&["layout.self"]);
        let eval_unknown =
            evaluate_embed(&cert_host, &unknown_child, &[], &waived, &PROVIDER_REGISTRY);
        prop_assert_eq!(eval_unknown.admitted(), waive_unknown);
    }

    #[test]
    fn work_surfaces_monotonic_items_title_bounds_and_append_only_docs(
        title_a in "[a-zA-Z0-9 ]{1,32}",
        title_b in "[a-zA-Z0-9 ]{1,32}",
        chunk_a in "[a-zA-Z0-9]{1,24}",
        chunk_b in "[a-zA-Z0-9]{1,24}",
    ) {
        // Production create_item refuses blank titles (BadInput).
        prop_assume!(!title_a.trim().is_empty() && !title_b.trim().is_empty());
        let world = "work-prop";
        let t0 = 1_800_000_000u64;
        let owner = SurfaceActor::owner("owner");
        let mut registry = RoleRegistry::new(world);
        registry.install_starters("owner", t0);

        let mut surfaces = WorkSurfaces::new(world);
        prop_assert!(
            surfaces
                .define_board(&owner, BoardDefinition::starter("tasks"), t0)
                .is_ok()
        );

        let draft_a = ItemDraft {
            title: title_a,
            description: String::new(),
            priority: Priority::Normal,
            blocked_by: BTreeSet::new(),
            artifacts: vec![],
        };
        let draft_b = ItemDraft {
            title: title_b,
            description: String::new(),
            priority: Priority::High,
            blocked_by: BTreeSet::new(),
            artifacts: vec![],
        };
        let id_a = surfaces.create_item(&registry, &owner, "tasks", draft_a, t0 + 1);
        let id_b = surfaces.create_item(&registry, &owner, "tasks", draft_b, t0 + 2);
        prop_assert_eq!(id_a, Ok(1));
        prop_assert_eq!(id_b, Ok(2));

        let oversize = ItemDraft {
            title: "x".repeat(MAX_TITLE_BYTES + 1),
            ..ItemDraft::default()
        };
        prop_assert!(
            surfaces
                .create_item(&registry, &owner, "tasks", oversize, t0 + 3)
                .is_err()
        );

        let doc_def = DocumentDefinition {
            name: "audit-log".to_owned(),
            conflict_model: ConflictModel::AppendOnly,
            roles: BTreeMap::from([(
                "owner".to_owned(),
                DocumentPermissions {
                    read: true,
                    edit: true,
                    review: true,
                },
            )]),
        };
        prop_assert!(surfaces.define_document(&owner, doc_def, t0 + 4).is_ok());

        let rev1 = surfaces.edit_document(
            &registry,
            &owner,
            "audit-log",
            EditOp::Append {
                text: chunk_a.clone(),
            },
            // The seen revision is the document's content revision:
            // 0 before the first edit. `define_document` starts the
            // history empty and `check_decision` compares against
            // the last history revision (work_surfaces.rs
            // `edit_document`: "0 before the first edit"); the value
            // `define_document` returns is the definition version, a
            // different counter.
            0,
            t0 + 5,
        );
        prop_assert!(rev1.is_ok());
        if let Ok(r1) = rev1 {
            let replace_err = surfaces.edit_document(
                &registry,
                &owner,
                "audit-log",
                EditOp::Replace {
                    text: "overwrite".to_owned(),
                },
                r1,
                t0 + 6,
            );
            prop_assert!(replace_err.is_err());

            let rev2 = surfaces.edit_document(
                &registry,
                &owner,
                "audit-log",
                EditOp::Append {
                    text: chunk_b.clone(),
                },
                r1,
                t0 + 7,
            );
            prop_assert!(rev2.is_ok());
            let view = surfaces.document(&registry, &owner, "audit-log", t0 + 8);
            prop_assert!(view.is_ok());
            if let Ok(doc_view) = view {
                prop_assert!(doc_view.content.starts_with(&chunk_a));
                prop_assert!(doc_view.content.ends_with(&chunk_b));
            }
        }
    }
}
