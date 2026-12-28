//! Cross-module property-based tests spanning `work_surfaces`,
//! `world_caps::client`, and `performance_rank` in `id-caps`.
//!
//! Producer batch: `id-caps-work-surfaces-client-perf-rank-props-134931z-v1`
//! (Refs #20785, Refs #4403).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::{
    BoardDefinition, CatchUp, ConflictModel, DocumentDefinition, EditOp, ItemDraft, Priority,
    ReviewState, SurfaceActor, SurfaceError, SurfaceId, SurfaceView, WorkSurfaces,
};
use id_caps::world_caps::{
    CATALOG, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME, CapLedger,
    DefaultCeiling, MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES,
    PROVIDER_REGISTRY, ProviderBound, ProviderKind, ProviderSide, RequiredScope,
};
use proptest::prelude::*;

fn arb_measurement() -> impl Strategy<Value = PerformanceMeasurement> {
    (
        0u64..=(6u64 << 30),
        0u64..=8_000_000,
        0u64..=(700u64 << 20),
        0u64..=40_000,
    )
        .prop_map(
            |(wasm_memory_bytes, per_tick_fuel, blob_download_bytes, media_complexity)| {
                PerformanceMeasurement {
                    wasm_memory_bytes,
                    per_tick_fuel,
                    blob_download_bytes,
                    media_complexity,
                }
            },
        )
}

fn arb_rank() -> impl Strategy<Value = PerformanceRank> {
    (0..PerformanceRank::ALL.len()).prop_map(|idx| PerformanceRank::ALL[idx])
}

fn arb_trust() -> impl Strategy<Value = PetnameTrust> {
    prop_oneof![
        Just(PetnameTrust::Trusted),
        Just(PetnameTrust::Known),
        Just(PetnameTrust::Stranger),
        Just(PetnameTrust::Untrusted),
    ]
}

fn arb_catalog_cap() -> impl Strategy<Value = String> {
    (0..CATALOG.len()).prop_map(|idx| CATALOG[idx].to_owned())
}

fn arb_catalog_set(max_len: usize) -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(arb_catalog_cap(), 0..=max_len)
}

fn arb_surface_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,14}"
}

fn arb_nonempty_text() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 _.-]{1,32}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// 1. `performance_rank::classify` is monotone across all four resource
    /// dimensions and equals the maximum (worst) single-dimension classification.
    #[test]
    fn prop_performance_rank_monotonicity_across_all_four_dimensions(
        a in arb_measurement(),
        dw in 0u64..=(2u64 << 30),
        df in 0u64..=2_000_000,
        db in 0u64..=(200u64 << 20),
        dm in 0u64..=10_000,
    ) {
        let b = PerformanceMeasurement {
            wasm_memory_bytes: a.wasm_memory_bytes.saturating_add(dw),
            per_tick_fuel: a.per_tick_fuel.saturating_add(df),
            blob_download_bytes: a.blob_download_bytes.saturating_add(db),
            media_complexity: a.media_complexity.saturating_add(dm),
        };
        let rank_a = classify(&a);
        let rank_b = classify(&b);
        prop_assert!(rank_a <= rank_b);

        let dim_ranks = [
            classify(&PerformanceMeasurement {
                wasm_memory_bytes: a.wasm_memory_bytes,
                per_tick_fuel: 0,
                blob_download_bytes: 0,
                media_complexity: 0,
            }),
            classify(&PerformanceMeasurement {
                wasm_memory_bytes: 0,
                per_tick_fuel: a.per_tick_fuel,
                blob_download_bytes: 0,
                media_complexity: 0,
            }),
            classify(&PerformanceMeasurement {
                wasm_memory_bytes: 0,
                per_tick_fuel: 0,
                blob_download_bytes: a.blob_download_bytes,
                media_complexity: 0,
            }),
            classify(&PerformanceMeasurement {
                wasm_memory_bytes: 0,
                per_tick_fuel: 0,
                blob_download_bytes: 0,
                media_complexity: a.media_complexity,
            }),
        ];
        let worst = dim_ranks
            .into_iter()
            .max()
            .unwrap_or(PerformanceRank::Excellent);
        prop_assert_eq!(rank_a, worst);
    }

    /// 2. `PerformanceRank` string/JSON round-trip and exact ceiling boundaries
    /// step cleanly across all 5 ranks without skipping or inverting order.
    #[test]
    fn prop_performance_rank_ceiling_boundaries_and_serde_roundtrip(
        rank_idx in 0usize..5,
    ) {
        const FUEL_CEILINGS: [u64; 5] = [10_000, 50_000, 200_000, 1_000_000, 5_000_000];
        let rank = PerformanceRank::ALL[rank_idx];
        prop_assert_eq!(format!("{rank}"), rank.as_str());

        let Ok(encoded) = serde_json::to_string(&rank) else {
            return Err(TestCaseError::fail("PerformanceRank must serialize"));
        };
        let Ok(decoded) = serde_json::from_str::<PerformanceRank>(&encoded) else {
            return Err(TestCaseError::fail("PerformanceRank must deserialize"));
        };
        prop_assert_eq!(decoded, rank);

        let at_ceiling = PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: FUEL_CEILINGS[rank_idx],
            blob_download_bytes: 0,
            media_complexity: 0,
        };
        prop_assert_eq!(classify(&at_ceiling), rank);

        let above_ceiling = PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: FUEL_CEILINGS[rank_idx].saturating_add(1),
            blob_download_bytes: 0,
            media_complexity: 0,
        };
        let expected_next = if rank_idx + 1 < PerformanceRank::ALL.len() {
            PerformanceRank::ALL[rank_idx + 1]
        } else {
            PerformanceRank::VeryPoor
        };
        prop_assert_eq!(classify(&above_ceiling), expected_next);
    }

    /// 3. `shield_action` and `shield_decision` enforce the exact trust × rank
    /// policy table: `Show` whenever `rank <= minimum`, and trust-tiered
    /// degradation/fallback/blocking whenever `rank > minimum`.
    #[test]
    fn prop_shield_action_and_decision_table_invariants(
        measurement in arb_measurement(),
        minimum in arb_rank(),
        trust in arb_trust(),
    ) {
        let decision = shield_decision(&measurement, minimum, trust);
        let expected_rank = classify(&measurement);
        prop_assert_eq!(decision.rank, expected_rank);
        prop_assert_eq!(decision.minimum, minimum);
        prop_assert_eq!(decision.trust, trust);
        prop_assert_eq!(
            decision.action,
            shield_action(expected_rank, minimum, trust)
        );

        if expected_rank <= minimum {
            prop_assert_eq!(decision.action, ShieldAction::Show);
        } else {
            let expected = match trust {
                PetnameTrust::Trusted => ShieldAction::Degrade,
                PetnameTrust::Known => ShieldAction::SubstituteFallback,
                PetnameTrust::Stranger | PetnameTrust::Untrusted => ShieldAction::Block,
            };
            prop_assert_eq!(decision.action, expected);
        }
    }

    /// 4. Every client-side provider in `CLIENT_CATALOG_ENTRIES` is registered in
    /// `PROVIDER_REGISTRY`, excluded from every default ceiling and from the
    /// legacy host `CATALOG`, and carries its exact response-byte bound.
    #[test]
    fn prop_client_catalog_entries_excluded_from_default_ceiling_and_legacy_catalog(
        entry_idx in 0..CLIENT_CATALOG_ENTRIES.len(),
    ) {
        let manifest = &CLIENT_CATALOG_ENTRIES[entry_idx];
        prop_assert_eq!(manifest.side, ProviderSide::Client);
        prop_assert_eq!(manifest.default_ceiling, DefaultCeiling::Excluded);
        prop_assert_eq!(manifest.required_scope, RequiredScope::Join);
        prop_assert_eq!(manifest.kind, ProviderKind::Request);
        prop_assert_eq!(manifest.version, 1);

        prop_assert!(PROVIDER_REGISTRY.get(manifest.name).is_some());
        prop_assert!(!PROVIDER_REGISTRY.default_ceiling_names().contains(manifest.name));
        prop_assert!(!CATALOG.contains(&manifest.name));

        let expected_resp_cap = if manifest.name == CLIENT_FILE_READ_NAME {
            MAX_CLIENT_FILE_READ_BYTES
        } else {
            prop_assert_eq!(manifest.name, CLIENT_NOTIFY_NAME);
            MAX_CLIENT_NOTIFY_RESPONSE_BYTES
        };
        prop_assert!(
            manifest
                .bounds
                .contains(&ProviderBound::ResponseBytes(expected_resp_cap))
        );
    }

    /// 5. Client-side providers never leak into a `CapLedger`'s effective set
    /// from host grants alone, and require BOTH explicit grant and ceiling allowance.
    #[test]
    fn prop_client_providers_require_explicit_world_and_ceiling_grant(
        host_grants in arb_catalog_set(8),
        entry_idx in 0..CLIENT_CATALOG_ENTRIES.len(),
    ) {
        let client_cap = CLIENT_CATALOG_ENTRIES[entry_idx].name;
        let host_ceiling = PROVIDER_REGISTRY.default_ceiling_names();

        let mut ledger_host_only = CapLedger::new(host_grants.clone(), false);
        ledger_host_only.set_allowed(host_ceiling.clone());
        prop_assert!(!ledger_host_only.effective().contains(client_cap));

        // Granting without ceiling allowance must still deny.
        let mut grants_with_client = host_grants;
        grants_with_client.insert(client_cap.to_owned());
        let mut ledger_granted_only = CapLedger::new(grants_with_client.clone(), false);
        ledger_granted_only.set_allowed(host_ceiling.clone());
        prop_assert!(!ledger_granted_only.effective().contains(client_cap));

        // Both granted and allowed admits the client capability.
        let mut ceiling_with_client = host_ceiling;
        ceiling_with_client.insert(client_cap.to_owned());
        let mut ledger_both = CapLedger::new(grants_with_client, false);
        ledger_both.set_allowed(ceiling_with_client);
        prop_assert!(ledger_both.effective().contains(client_cap));
    }

    /// 6. `WorkSurfaces` board claim lifecycle enforces single-holder contention
    /// while a lease is live and expires claims strictly at `now >= expires_at`.
    #[test]
    fn prop_work_surfaces_board_lifecycle_claim_contention_and_expiry(
        board_name in arb_surface_name(),
        title in arb_nonempty_text().prop_filter("title must not be blank", |t| !t.trim().is_empty()),
        now in 1u64..1_000_000,
        lease_secs in 1u64..86_400,
    ) {
        let mut surfaces = WorkSurfaces::new("world-prop");
        let registry = RoleRegistry::new("world-prop");
        let owner_a = SurfaceActor::owner("owner-a");
        let owner_b = SurfaceActor::owner("owner-b");

        let mut def = BoardDefinition::starter(&board_name);
        def.claim_lease_secs = lease_secs;
        let Ok(_) = surfaces.define_board(&owner_a, def, now) else {
            return Err(TestCaseError::fail("starter board definition must succeed"));
        };

        let draft = ItemDraft {
            title,
            priority: Priority::Normal,
            ..ItemDraft::default()
        };
        let Ok(item_id) = surfaces.create_item(&registry, &owner_a, &board_name, draft, now) else {
            return Err(TestCaseError::fail("item creation must succeed"));
        };
        prop_assert_eq!(item_id, 1);

        let Ok(claim) = surfaces.claim(&registry, &owner_a, &board_name, item_id, 1, now) else {
            return Err(TestCaseError::fail("initial claim must succeed"));
        };
        prop_assert_eq!(claim.epoch, 1);
        prop_assert_eq!(claim.expires_at, now.saturating_add(lease_secs));

        // Contention before expiry is refused.
        let contended = surfaces.claim(
            &registry,
            &owner_b,
            &board_name,
            item_id,
            2,
            now.saturating_add(lease_secs - 1),
        );
        prop_assert!(matches!(contended, Err(SurfaceError::Contended { .. })), "expected Contended");

        // Just before expiry: nothing expires.
        let before = surfaces.expire_claims(now.saturating_add(lease_secs - 1));
        prop_assert!(before.is_empty());

        // At exact expiry timestamp: claim expires.
        let expired = surfaces.expire_claims(now.saturating_add(lease_secs));
        prop_assert_eq!(expired, vec![(board_name, item_id)]);
    }

    /// 7. Stale-version writes on a `WorkSurfaces` board are refused with
    /// `SurfaceError::Stale` carrying the current version and audited as `refused:stale`.
    #[test]
    fn prop_work_surfaces_stale_version_refusal_and_audit_trail(
        board_name in arb_surface_name(),
        title in arb_nonempty_text().prop_filter("title must not be blank", |t| !t.trim().is_empty()),
        now in 1u64..1_000_000,
    ) {
        let mut surfaces = WorkSurfaces::new("world-stale");
        let registry = RoleRegistry::new("world-stale");
        let owner = SurfaceActor::owner("owner");

        let Ok(_) = surfaces.define_board(&owner, BoardDefinition::starter(&board_name), now)
        else {
            return Err(TestCaseError::fail("board definition must succeed"));
        };
        let Ok(item_id) = surfaces.create_item(
            &registry,
            &owner,
            &board_name,
            ItemDraft {
                title,
                ..ItemDraft::default()
            },
            now,
        ) else {
            return Err(TestCaseError::fail("item creation must succeed"));
        };

        let Ok(v2) = surfaces.move_item(&registry, &owner, &board_name, item_id, "doing", 1, now)
        else {
            return Err(TestCaseError::fail("move from todo to doing must succeed"));
        };
        prop_assert_eq!(v2, 2);

        let stale_res = surfaces.move_item(&registry, &owner, &board_name, item_id, "review", 1, now);
        prop_assert!(matches!(
            stale_res,
            Err(SurfaceError::Stale {
                seen: 1,
                current: 2,
                ..
            })
        ), "expected Stale seen=1 current=2");
        let last_event = surfaces.events().last();
        prop_assert!(matches!(
            last_event,
            Some(ev) if ev.outcome == "refused:stale"
        ));
    }

    /// 8. `ConflictModel::AppendOnly` documents reject `EditOp::Replace` with
    /// `SurfaceError::WrongModel` and reconstruct exact historical prefixes via `document_at`.
    #[test]
    fn prop_work_surfaces_append_only_document_refuses_replace_and_tracks_revisions(
        doc_name in arb_surface_name(),
        chunks in prop::collection::vec(arb_nonempty_text(), 1..=4),
        now in 1u64..1_000_000,
    ) {
        let mut surfaces = WorkSurfaces::new("world-doc");
        let registry = RoleRegistry::new("world-doc");
        let owner = SurfaceActor::owner("owner");

        let def = DocumentDefinition {
            name: doc_name.clone(),
            conflict_model: ConflictModel::AppendOnly,
            roles: BTreeMap::new(),
        };
        let Ok(_) = surfaces.define_document(&owner, def, now) else {
            return Err(TestCaseError::fail("document definition must succeed"));
        };

        let replace_err = surfaces.edit_document(
            &registry,
            &owner,
            &doc_name,
            EditOp::Replace {
                text: "forbidden".to_owned(),
            },
            0,
            now,
        );
        prop_assert_eq!(replace_err, Err(SurfaceError::WrongModel));

        let mut expected_prefixes = Vec::new();
        let mut acc = String::new();
        for (idx, chunk) in chunks.iter().enumerate() {
            let expected_rev = (idx as u64) + 1;
            let Ok(rev) = surfaces.edit_document(
                &registry,
                &owner,
                &doc_name,
                EditOp::Append {
                    text: chunk.clone(),
                },
                idx as u64,
                now.saturating_add(expected_rev),
            ) else {
                return Err(TestCaseError::fail("append edit must succeed"));
            };
            prop_assert_eq!(rev, expected_rev);
            acc.push_str(chunk);
            expected_prefixes.push(acc.clone());
        }

        for (idx, prefix) in expected_prefixes.iter().enumerate() {
            let rev = (idx as u64) + 1;
            let Ok(at_rev) = surfaces.document_at(&registry, &owner, &doc_name, rev, now) else {
                return Err(TestCaseError::fail("document_at must reconstruct revision"));
            };
            prop_assert_eq!(&at_rev, prefix);
        }
    }

    /// 9. On `ConflictModel::LastWriterWins` documents, any accepted edit resets
    /// `ReviewState` back to `Draft`, and edits against an older revision return
    /// `SurfaceError::StaleDecision` with the missed edit list.
    #[test]
    fn prop_work_surfaces_document_stale_decision_and_review_reset(
        doc_name in arb_surface_name(),
        first_text in arb_nonempty_text(),
        second_text in arb_nonempty_text(),
        now in 1u64..1_000_000,
    ) {
        let mut surfaces = WorkSurfaces::new("world-lww");
        let registry = RoleRegistry::new("world-lww");
        let owner = SurfaceActor::owner("owner");

        let def = DocumentDefinition {
            name: doc_name.clone(),
            conflict_model: ConflictModel::LastWriterWins,
            roles: BTreeMap::new(),
        };
        let Ok(_) = surfaces.define_document(&owner, def, now) else {
            return Err(TestCaseError::fail("LWW document definition must succeed"));
        };

        let Ok(r1) = surfaces.edit_document(
            &registry,
            &owner,
            &doc_name,
            EditOp::Replace { text: first_text },
            0,
            now,
        ) else {
            return Err(TestCaseError::fail("first replace must succeed"));
        };
        prop_assert_eq!(r1, 1);

        let Ok(()) = surfaces.review_document(
            &registry,
            &owner,
            &doc_name,
            ReviewState::Approved,
            1,
            now,
        ) else {
            return Err(TestCaseError::fail("review at rev 1 must succeed"));
        };

        let Ok(r2) = surfaces.edit_document(
            &registry,
            &owner,
            &doc_name,
            EditOp::Replace {
                text: second_text.clone(),
            },
            1,
            now.saturating_add(1),
        ) else {
            return Err(TestCaseError::fail("second replace must succeed"));
        };
        prop_assert_eq!(r2, 2);

        let Ok(view) = surfaces.document(&registry, &owner, &doc_name, now.saturating_add(1)) else {
            return Err(TestCaseError::fail("document read must succeed"));
        };
        prop_assert_eq!(view.review, ReviewState::Draft);
        prop_assert_eq!(&view.content, &second_text);

        let stale = surfaces.edit_document(
            &registry,
            &owner,
            &doc_name,
            EditOp::Append {
                text: "late".to_owned(),
            },
            0,
            now.saturating_add(2),
        );
        prop_assert!(matches!(
            stale,
            Err(SurfaceError::StaleDecision(ref sd)) if sd.current == 2 && sd.missed.len() == 2
        ));
    }

    /// 10. `WorkSurfaces::catch_up` returns empty `Diffs` when current, falls back
    /// to a full `Snapshot` once retention prunes older revisions, and compact
    /// snapshot payloads classify as `PerformanceRank::Excellent`.
    #[test]
    fn prop_work_surfaces_catch_up_diffs_vs_snapshot_and_retention_invariants(
        doc_name in arb_surface_name(),
        retained in 1usize..=3,
        chunks in prop::collection::vec(arb_nonempty_text(), 4..=6),
        now in 1u64..1_000_000,
    ) {
        let mut surfaces = WorkSurfaces::with_retention("world-catchup", retained);
        let registry = RoleRegistry::new("world-catchup");
        let owner = SurfaceActor::owner("owner");

        let def = DocumentDefinition {
            name: doc_name.clone(),
            conflict_model: ConflictModel::AppendOnly,
            roles: BTreeMap::new(),
        };
        let Ok(_) = surfaces.define_document(&owner, def, now) else {
            return Err(TestCaseError::fail("document definition must succeed"));
        };

        for (idx, chunk) in chunks.iter().enumerate() {
            let Ok(_) = surfaces.edit_document(
                &registry,
                &owner,
                &doc_name,
                EditOp::Append {
                    text: chunk.clone(),
                },
                idx as u64,
                now.saturating_add((idx as u64) + 1),
            ) else {
                return Err(TestCaseError::fail("append edit must succeed"));
            };
        }

        let current_rev = surfaces.revision();
        let sid = SurfaceId::Document(doc_name);

        let Ok(caught_up) = surfaces.catch_up(&registry, &owner, &sid, current_rev, now) else {
            return Err(TestCaseError::fail("catch_up at current rev must succeed"));
        };
        prop_assert!(matches!(
            caught_up,
            CatchUp::Diffs { through, ref changes } if through == current_rev && changes.is_empty()
        ), "expected empty Diffs through current_rev");

        let Ok(pruned) = surfaces.catch_up(&registry, &owner, &sid, 0, now) else {
            return Err(TestCaseError::fail("catch_up from rev 0 must fall back to snapshot"));
        };
        let CatchUp::Snapshot { through, view } = pruned else {
            return Err(TestCaseError::fail("expected Snapshot after retention pruning"));
        };
        prop_assert_eq!(through, current_rev);
        let SurfaceView::Document(doc_view) = view else {
            return Err(TestCaseError::fail("expected Document snapshot view"));
        };

        let measurement = PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: doc_view.content.len() as u64,
            media_complexity: 0,
        };
        prop_assert_eq!(classify(&measurement), PerformanceRank::Excellent);
    }
}
