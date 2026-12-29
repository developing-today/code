//! Cross-module property-based tests for `revocation_freshness`, `constitution`,
//! and `storage_needs` (audit batch 2026-12-24T19:48:38Z).
//!
//! Covers `FreshnessContract::stricter_of` semilattice and refusal precedence,
//! `Charter::validate` / `Threshold::met_by` u128 overflow safety / `ratify`
//! authority partitioning and amendment delay, and `storage_needs_from_app_toml`
//! parsing, ephemeral classification, and fail-closed rejection paths.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::constitution::{
    Authority, Charter, ConstitutionError, MAX_APPEAL_LEVELS, MAX_PERIOD_MS,
    MAX_PRE_APPROVAL_REVIEWERS, Outcome, Power, Proposal, Tally, Threshold, ratify,
};
use id_caps::revocation_freshness::{
    FreshnessContract, FreshnessRefusal, NamespaceContracts, PolicyPosition, decide,
};
use id_caps::storage_needs::{
    JournalOrdering, LOCATION_FIELDS, MAX_NEED_NAME_BYTES, NeedKind, NeedSpec, Retention,
    StorageNeedsError, storage_needs_from_app_toml,
};
use id_core::freshness::{Frontier, InputFrontier, InputId};
use proptest::prelude::*;

fn rel_frontier(rev: u64, roles: u64) -> Frontier {
    Frontier::from_inputs(vec![
        (InputId::new("revocations"), InputFrontier::relation(rev)),
        (InputId::new("roles"), InputFrontier::relation(roles)),
    ])
}

fn arb_power() -> impl Strategy<Value = Power> {
    (0..Power::ALL.len()).prop_map(|i| Power::ALL[i])
}

fn arb_valid_charter() -> impl Strategy<Value = Charter> {
    (
        1u8..=100u8,
        51u8..=100u8,
        0u8..=100u8,
        0u8..=100u8,
        0u64..=MAX_PERIOD_MS,
        0u64..=MAX_PERIOD_MS,
        1u8..=MAX_APPEAL_LEVELS,
        1u8..=MAX_PRE_APPROVAL_REVIEWERS,
    )
        .prop_map(|(oq, oa, dq, da, notice, delay, levels, revs)| Charter {
            ordinary: Threshold {
                quorum_percent: oq,
                approve_percent: oa,
            },
            amendment: Threshold {
                quorum_percent: oq.saturating_add(dq).min(100),
                approve_percent: oa.saturating_add(da).min(100),
            },
            notice_ms: notice,
            amendment_delay_ms: delay,
            appeal_levels: levels,
            appeal_window_ms: 1_000,
            moderator_term_ms: 1_000,
            recall: Threshold {
                quorum_percent: oq,
                approve_percent: oa,
            },
            pre_approval: false,
            pre_approval_reviewers: revs,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_revocation_freshness_stricter_of_semilattice_and_precedence(
        age_a in prop::option::of(0u64..=3_600u64),
        age_b in prop::option::of(0u64..=3_600u64),
        req_rev in 1u64..=500u64,
        have_rev in 0u64..=500u64,
        confirmed_at in prop::option::of(0u64..=10_000u64),
        now in 0u64..=10_000u64,
    ) {
        let mut ca = FreshnessContract::serve_and_name();
        if let Some(a) = age_a {
            ca = ca.with_max_age(a);
        }
        let mut cb = FreshnessContract::at_least(rel_frontier(req_rev, 1));
        if let Some(b) = age_b {
            cb = cb.with_max_age(b);
        }

        // Commutativity and idempotence of stricter_of.
        let ab = ca.stricter_of(&cb).unwrap();
        let ba = cb.stricter_of(&ca).unwrap();
        prop_assert_eq!(&ab, &ba);
        prop_assert_eq!(ab.stricter_of(&ab).unwrap(), ab.clone());
        prop_assert!(ab.is_fail_closed());

        // Frontier check takes strict precedence over confirmation age / clock skew.
        let pos = match confirmed_at {
            Some(at) => PolicyPosition::confirmed(rel_frontier(have_rev, 1), at),
            None => PolicyPosition::unconfirmed(rel_frontier(have_rev, 1)),
        };
        let dec = decide("ns.alpha", &ab, &pos, now);
        if have_rev < req_rev {
            prop_assert!(dec.is_refused());
            let r = dec.refusal().unwrap();
            prop_assert!(r.is_frontier_mismatch());
            prop_assert!(!r.is_temporal());
            prop_assert!(matches!(r, FreshnessRefusal::Behind { .. }), "expected FreshnessRefusal::Behind");
        } else if let Some(max_age) = ab.max_age_secs() {
            match confirmed_at {
                None => prop_assert_eq!(dec.refusal(), Some(&FreshnessRefusal::NeverConfirmed)),
                Some(at) if at > now => prop_assert_eq!(
                    dec.refusal(),
                    Some(&FreshnessRefusal::ConfirmedInFuture { confirmed_at: at, now })
                ),
                Some(at) if now - at > max_age => prop_assert_eq!(
                    dec.refusal(),
                    Some(&FreshnessRefusal::Stale {
                        age_secs: now - at,
                        max_age_secs: max_age,
                    })
                ),
                Some(_) => {
                    prop_assert!(dec.is_served());
                    let rp = dec.position().unwrap();
                    prop_assert_eq!(rp.namespace.as_str(), "ns.alpha");
                    prop_assert_eq!(rp.contract, ab.label());
                    prop_assert!(!rp.describe().is_empty());
                }
            }
        } else {
            prop_assert!(dec.is_served());
        }

        // NamespaceContracts declare/undeclare fallback to default.
        let mut ns = NamespaceContracts::new();
        prop_assert!(!ns.is_declared("ns.alpha"));
        prop_assert_eq!(ns.declare("ns.alpha", ab.clone()), None);
        prop_assert!(ns.is_declared("ns.alpha"));
        prop_assert_eq!(ns.contract_for("ns.alpha"), &ab);
        prop_assert_eq!(ns.undeclare("ns.alpha"), Some(ab));
        prop_assert_eq!(ns.contract_for("ns.alpha"), ns.default_contract());
    }

    #[test]
    fn prop_constitution_charter_validation_and_threshold_u128_safety(
        quorum in 1u8..=100u8,
        approve_pct in 51u8..=100u8,
        eligible in any::<u64>(),
        approve in any::<u64>(),
        reject in any::<u64>(),
    ) {
        let t = Threshold {
            quorum_percent: quorum,
            approve_percent: approve_pct,
        };
        let tally = Tally {
            eligible,
            approve,
            reject,
        };
        let met = t.met_by(tally);
        let cast = u128::from(approve) + u128::from(reject);
        if eligible == 0 || cast > u128::from(eligible) {
            prop_assert!(!met);
        }
        // Monotonicity: adding one approval (when within eligible) never flips true -> false.
        if met && cast < u128::from(eligible) && approve < u64::MAX {
            let stronger = Tally {
                eligible,
                approve: approve + 1,
                reject,
            };
            prop_assert!(t.met_by(stronger));
        }

        // Weak amendment is rejected when amendment quorum < ordinary quorum.
        if quorum > 1 {
            let mut weak = Charter::default();
            weak.ordinary = Threshold {
                quorum_percent: quorum,
                approve_percent: approve_pct,
            };
            weak.amendment = Threshold {
                quorum_percent: quorum - 1,
                approve_percent: approve_pct,
            };
            prop_assert_eq!(weak.validate(), Err(ConstitutionError::WeakAmendment));
        }
    }

    #[test]
    fn prop_constitution_ratify_authority_partition_and_amendment_delay(
        charter in arb_valid_charter(),
        next_charter in arb_valid_charter(),
        power in arb_power(),
        opened_at_ms in 0u64..=1_000_000_000u64,
        elapsed_ms in 0u64..=(MAX_PERIOD_MS + 10_000),
    ) {
        let now_ms = opened_at_ms.saturating_add(elapsed_ms);
        let passing_tally = Tally {
            eligible: 100,
            approve: 100,
            reject: 0,
        };
        let amends = power == Power::AmendCharter;
        let proposal = Proposal {
            power,
            opened_at_ms,
            amended: if amends { Some(next_charter.clone()) } else { None },
        };

        // Mismatched `amended` field is always refused.
        let bad_proposal = Proposal {
            power,
            opened_at_ms,
            amended: if amends { None } else { Some(next_charter) },
        };
        prop_assert_eq!(
            ratify(&charter, &bad_proposal, passing_tally, now_ms),
            Err(ConstitutionError::AmendmentMismatch)
        );

        let out = ratify(&charter, &proposal, passing_tally, now_ms).unwrap();
        match power.authority() {
            Authority::Invariant => prop_assert_eq!(out, Outcome::Forbidden),
            Authority::HostOperator => prop_assert_eq!(out, Outcome::HostOnly),
            Authority::WorldAdmin | Authority::Community => {
                let until_ms = opened_at_ms.saturating_add(charter.notice_ms);
                if now_ms < until_ms {
                    prop_assert_eq!(out, Outcome::NoticePending { until_ms });
                } else if power.authority() == Authority::WorldAdmin {
                    prop_assert_eq!(out, Outcome::AwaitsAdmin);
                } else if amends {
                    // Uses current charter's amendment_delay_ms, never the new charter's.
                    prop_assert_eq!(
                        out,
                        Outcome::Effective {
                            effective_at_ms: now_ms.saturating_add(charter.amendment_delay_ms),
                        }
                    );
                } else {
                    prop_assert_eq!(out, Outcome::Effective { effective_at_ms: now_ms });
                }
            }
        }
    }

    #[test]
    fn prop_storage_needs_toml_roundtrip_and_ephemeral_classification(
        j_name in "[a-z][a-z0-9_]{0,12}",
        s_name in "[a-z][a-z0-9_]{0,12}",
        max_entry in 1u64..=1_000_000u64,
        scratch_bytes in 1u64..=1_000_000u64,
        days in 1u64..=3650u64,
        j_required in any::<bool>(),
        only_scratch in any::<bool>(),
    ) {
        prop_assume!(j_name != s_name);

        for kind in NeedKind::ALL {
            prop_assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
            prop_assert_eq!(kind.to_string(), kind.as_str());
        }
        for ord in JournalOrdering::ALL {
            prop_assert_eq!(JournalOrdering::parse(ord.as_str()), Some(ord));
        }

        let toml_src = if only_scratch {
            format!(
                "[storage.needs.{s_name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {scratch_bytes}\n"
            )
        } else {
            format!(
                "[storage.needs.{j_name}]\nkind = \"durable_journal\"\nscope = \"world_run\"\nordering = \"strict_chain\"\nmax_entry_bytes = {max_entry}\nretention = \"days({days})\"\nrequired = {j_required}\n\n[storage.needs.{s_name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {scratch_bytes}\n"
            )
        };

        let parsed = storage_needs_from_app_toml(&toml_src).unwrap();
        prop_assert!(!parsed.is_empty());
        prop_assert_eq!(parsed.is_ephemeral_only(), only_scratch);

        if !only_scratch {
            let jn = parsed.needs.get(&j_name).unwrap();
            prop_assert_eq!(jn.required, j_required);
            prop_assert_eq!(jn.spec.kind(), NeedKind::DurableJournal);
            if let NeedSpec::DurableJournal { max_entry_bytes, retention, .. } = &jn.spec {
                prop_assert_eq!(*max_entry_bytes, max_entry);
                prop_assert_eq!(*retention, Retention::Days(days));
            }
            let reqs: Vec<&str> = parsed.required().collect();
            prop_assert_eq!(reqs.contains(&j_name.as_str()), j_required);
            prop_assert!(reqs.contains(&s_name.as_str()));
        }
    }

    #[test]
    fn prop_storage_needs_rejection_paths_location_and_bounds(
        loc_idx in 0..LOCATION_FIELDS.len(),
        total in 1u64..=100_000u64,
        extra in 1u64..=100_000u64,
        overlong_extra in 1usize..=8usize,
    ) {
        // Every LOCATION_FIELDS entry is refused with LocationField.
        let loc_field = LOCATION_FIELDS[loc_idx];
        let loc_toml = format!(
            "[storage.needs.scratch]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 1024\n{loc_field} = \"bad\"\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&loc_toml),
            Err(StorageNeedsError::LocationField {
                need: "scratch".to_owned(),
                field: loc_field.to_owned(),
            })
        );

        // BlobQuota with max_object_bytes > max_total_bytes -> ObjectExceedsTotal.
        let obj = total + extra;
        let blob_toml = format!(
            "[storage.needs.blobs]\nkind = \"blob_quota\"\nscope = \"world\"\nmax_total_bytes = {total}\nmax_object_bytes = {obj}\naccess = \"private_world\"\nrange_read = false\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&blob_toml),
            Err(StorageNeedsError::ObjectExceedsTotal {
                need: "blobs".to_owned(),
            })
        );

        // Scratch with survives_restart = true -> ScratchSurvivesRestart.
        let scratch_toml = "[storage.needs.tmp]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 64\nsurvives_restart = true\n";
        prop_assert_eq!(
            storage_needs_from_app_toml(scratch_toml),
            Err(StorageNeedsError::ScratchSurvivesRestart {
                need: "tmp".to_owned(),
            })
        );

        // Overlong need name -> InvalidName.
        let long_name = "a".repeat(MAX_NEED_NAME_BYTES + overlong_extra);
        let name_toml = format!(
            "[storage.needs.{long_name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 64\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&name_toml),
            Err(StorageNeedsError::InvalidName(long_name))
        );
    }
}
