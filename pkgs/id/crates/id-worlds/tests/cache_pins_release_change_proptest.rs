//! Property-based tests for [`id_worlds::world_cache_pins`] and
//! [`id_worlds::world`] release-change classification / downgrade planning.
//!
//! Wave 63 audit batch (`Refs #20785`).

use id_worlds::world::{
    ActivationRecord, DowngradePlan, DowngradeRefusal, ReleaseChange, ReleaseId,
    classify_release_change, plan_downgrade,
};
use id_worlds::world_cache_pins::{DEFAULT_PIN_GRACE_SECS, PinLedger, PinRefusal};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,12}"
}

fn arb_release_id() -> impl Strategy<Value = ReleaseId> {
    (arb_ident(), arb_ident(), arb_ident()).prop_map(
        |(publisher, content_hash, display_version)| ReleaseId {
            publisher,
            content_hash,
            display_version,
        },
    )
}

proptest! {
    /// PinLedger never allows a pinner to exceed a finite quota, rejects zero/unset quotas,
    /// and preserves single-owner exclusivity across distinct pinners.
    #[test]
    fn pin_ledger_quota_and_exclusivity_invariants(
        grace in 0_u64..=DEFAULT_PIN_GRACE_SECS,
        quota_a in 1_u64..=10_000,
        bytes_1 in 0_u64..=5_000,
        bytes_2 in 0_u64..=8_000,
        now in 0_u64..=1_000_000,
        term_delta in 0_u64..=100_000,
    ) {
        let mut ledger = PinLedger::new(grace);
        let until = now.saturating_add(term_delta);

        // Unconfigured pinner is always refused with NoQuota.
        prop_assert_eq!(
            ledger.pin("alice", "k1", bytes_1, until, now),
            Err(PinRefusal::NoQuota)
        );

        // Term strictly before `now` is refused with TermInPast even before quota checks.
        if now > 0 {
            prop_assert_eq!(
                ledger.pin("alice", "k1", bytes_1, now - 1, now),
                Err(PinRefusal::TermInPast)
            );
        }

        let demoted_initial = ledger.set_quota("alice", quota_a);
        prop_assert!(demoted_initial.is_empty());

        let r1 = ledger.pin("alice", "k1", bytes_1, until, now);
        if bytes_1 <= quota_a {
            prop_assert_eq!(r1, Ok(()));
            prop_assert_eq!(ledger.usage("alice"), bytes_1);
            prop_assert!(ledger.is_exempt("k1", now));
            prop_assert!(ledger.is_exempt("k1", until.saturating_add(grace)));

            // Another pinner with quota cannot hijack alice's pin.
            let _ = ledger.set_quota("bob", quota_a.saturating_add(bytes_1).max(1));
            prop_assert_eq!(
                ledger.pin("bob", "k1", 0, until, now),
                Err(PinRefusal::HeldByAnother("alice".to_owned()))
            );

            // Second pin for alice respects remaining quota.
            let r2 = ledger.pin("alice", "k2", bytes_2, until, now);
            let combined = bytes_1.saturating_add(bytes_2);
            if combined <= quota_a {
                prop_assert_eq!(r2, Ok(()));
                prop_assert_eq!(ledger.usage("alice"), combined);
            } else {
                prop_assert_eq!(
                    r2,
                    Err(PinRefusal::OverQuota {
                        would_hold: combined,
                        quota: quota_a,
                    })
                );
                prop_assert_eq!(ledger.usage("alice"), bytes_1);
            }
        } else {
            prop_assert_eq!(
                r1,
                Err(PinRefusal::OverQuota {
                    would_hold: bytes_1,
                    quota: quota_a,
                })
            );
            prop_assert_eq!(ledger.usage("alice"), 0);
        }
    }

    /// Renewing an existing pin keeps the later of the two terms and preserves `last_hit`,
    /// while `note_hit` advances `last_hit` monotonically.
    #[test]
    fn pin_renewal_keeps_max_term_and_monotonic_hit(
        bytes in 1_u64..=1_000,
        now in 10_u64..=500_000,
        delta_1 in 0_u64..=10_000,
        delta_2 in 0_u64..=10_000,
        hit_t in 0_u64..=600_000,
    ) {
        let mut ledger = PinLedger::default();
        let _ = ledger.set_quota("alice", 10_000);
        let until_1 = now.saturating_add(delta_1);
        let until_2 = now.saturating_add(delta_2);

        prop_assert_eq!(ledger.pin("alice", "entry", bytes, until_1, now), Ok(()));
        ledger.note_hit("entry", hit_t);
        let expected_hit = now.max(hit_t);
        if let Some(pin) = ledger.pin_of("entry") {
            prop_assert_eq!(pin.last_hit, expected_hit);
        } else {
            prop_assert!(false, "pin must exist after Ok");
        }

        prop_assert_eq!(ledger.pin("alice", "entry", bytes, until_2, now), Ok(()));
        if let Some(pin) = ledger.pin_of("entry") {
            prop_assert_eq!(pin.until, until_1.max(until_2));
            prop_assert_eq!(pin.last_hit, expected_hit);
        } else {
            prop_assert!(false, "pin must exist after renewal");
        }
    }

    /// Lowering a pinner's quota demotes coldest entries first until `usage <= new_quota`,
    /// and `sweep` demotes strictly those entries past `until + grace_secs`.
    #[test]
    fn pin_quota_cut_demotes_coldest_and_sweep_respects_grace(
        grace in 0_u64..=10_000,
        b1 in 10_u64..=500,
        b2 in 10_u64..=500,
        b3 in 10_u64..=500,
        new_quota in 0_u64..=1_600,
        sweep_at in 0_u64..=50_000,
    ) {
        let mut ledger = PinLedger::new(grace);
        let total = b1 + b2 + b3;
        let _ = ledger.set_quota("alice", total);

        prop_assert_eq!(ledger.pin("alice", "cold", b1, 1_000, 100), Ok(()));
        prop_assert_eq!(ledger.pin("alice", "warm", b2, 2_000, 200), Ok(()));
        prop_assert_eq!(ledger.pin("alice", "hot", b3, 3_000, 300), Ok(()));

        let demoted = ledger.set_quota("alice", new_quota);
        prop_assert!(ledger.usage("alice") <= new_quota);
        // Demoted order must follow ascending last_hit: cold -> warm -> hot.
        let expected_prefix = ["cold", "warm", "hot"];
        for (i, key) in demoted.iter().enumerate() {
            prop_assert_eq!(key.as_str(), expected_prefix[i]);
            prop_assert!(ledger.pin_of(key).is_none());
        }

        // Sweep removes exactly non-exempt pins and leaves lru_exempt consistent.
        let exempt_before = ledger.lru_exempt(sweep_at);
        let swept = ledger.sweep(sweep_at);
        for key in &swept {
            prop_assert!(!exempt_before.contains(key));
            prop_assert!(ledger.pin_of(key).is_none());
        }
        prop_assert_eq!(ledger.lru_exempt(sweep_at), exempt_before);
        // Second sweep at the same timestamp is idempotent.
        prop_assert!(ledger.sweep(sweep_at).is_empty());

        // Invalidate drops remaining pins regardless of term.
        let remaining: Vec<String> = ledger.lru_exempt(sweep_at).into_iter().collect();
        let refs: Vec<&str> = remaining.iter().map(String::as_str).collect();
        let dropped = ledger.invalidate(refs);
        prop_assert_eq!(dropped, remaining.len());
        prop_assert_eq!(ledger.usage("alice"), 0);
        prop_assert!(!ledger.revoke("cold"));
    }

    /// `classify_release_change` is reflexive (`SameArtifact`), ignores `display_version`
    /// when publisher & content_hash match, and prioritizes `PublisherChanged`.
    #[test]
    fn release_change_classification_invariants(
        a in arb_release_id(),
        b in arb_release_id(),
    ) {
        prop_assert_eq!(classify_release_change(&a, &a), ReleaseChange::SameArtifact);

        let same_content_diff_label = ReleaseId {
            publisher: a.publisher.clone(),
            content_hash: a.content_hash.clone(),
            display_version: format!("{}-alt", a.display_version),
        };
        prop_assert_eq!(
            classify_release_change(&a, &same_content_diff_label),
            ReleaseChange::SameArtifact
        );

        let actual = classify_release_change(&a, &b);
        if a.publisher != b.publisher {
            prop_assert_eq!(actual, ReleaseChange::PublisherChanged);
        } else if a.content_hash == b.content_hash {
            prop_assert_eq!(actual, ReleaseChange::SameArtifact);
        } else if a.display_version == b.display_version {
            prop_assert_eq!(actual, ReleaseChange::NewArtifactSameVersion);
        } else {
            prop_assert_eq!(actual, ReleaseChange::NewVersion);
        }
    }

    /// `plan_downgrade` enforces refusal precedence, safe-path priority, and exact
    /// JSON serde round-trips for all release-change types.
    #[test]
    fn downgrade_planner_precedence_and_serde_roundtrip(
        active in arb_release_id(),
        prior in arb_release_id(),
        activated_at_seq in 0_u64..=1_000_000,
        current_seq in 0_u64..=1_000_000,
        prior_checkpoint_retained in any::<bool>(),
        reverse_migration in any::<bool>(),
    ) {
        // NoPrior refuses regardless of flags.
        let no_prior_rec = ActivationRecord {
            active: active.clone(),
            prior: None,
            activated_at_seq,
            prior_checkpoint_retained,
        };
        prop_assert_eq!(
            plan_downgrade(&no_prior_rec, &prior, current_seq, reverse_migration),
            Err(DowngradeRefusal::NoPrior)
        );

        // ActivationRecord round-trips through JSON.
        let rec = ActivationRecord {
            active,
            prior: Some(prior.clone()),
            activated_at_seq,
            prior_checkpoint_retained,
        };
        let encoded = serde_json::to_string(&rec);
        prop_assert!(encoded.is_ok());
        if let Ok(json_str) = encoded {
            let decoded: Result<ActivationRecord, _> = serde_json::from_str(&json_str);
            prop_assert_eq!(decoded.ok(), Some(rec.clone()));
        }

        // Non-matching target is refused with NotPriorRelease.
        let wrong_target = ReleaseId {
            publisher: format!("{}-other", prior.publisher),
            content_hash: prior.content_hash.clone(),
            display_version: prior.display_version.clone(),
        };
        prop_assert_eq!(
            plan_downgrade(&rec, &wrong_target, current_seq, reverse_migration),
            Err(DowngradeRefusal::NotPriorRelease)
        );

        // Matching target follows exact precedence.
        let outcome = plan_downgrade(&rec, &prior, current_seq, reverse_migration);
        if current_seq < activated_at_seq {
            prop_assert_eq!(
                outcome.clone(),
                Err(DowngradeRefusal::JournalBehindActivation {
                    current: current_seq,
                    activated: activated_at_seq,
                })
            );
        } else {
            let since = current_seq - activated_at_seq;
            if since == 0 && prior_checkpoint_retained {
                prop_assert_eq!(
                    outcome.clone(),
                    Ok(DowngradePlan::RestoreCheckpoint {
                        checkpoint_seq: activated_at_seq,
                    })
                );
            } else if reverse_migration {
                prop_assert_eq!(
                    outcome.clone(),
                    Ok(DowngradePlan::ReverseMigrate {
                        carried_entries: since,
                    })
                );
            } else if prior_checkpoint_retained {
                prop_assert_eq!(
                    outcome.clone(),
                    Ok(DowngradePlan::RestoreCheckpointAndBranch {
                        checkpoint_seq: activated_at_seq,
                        branch_first_seq: activated_at_seq + 1,
                        branch_last_seq: current_seq,
                    })
                );
            } else {
                prop_assert_eq!(
                    outcome.clone(),
                    Err(DowngradeRefusal::NoSafePath { stranded: since })
                );
            }
        }

        // Any Ok(DowngradePlan) round-trips through JSON.
        if let Ok(plan) = outcome {
            let plan_json = serde_json::to_string(&plan);
            prop_assert!(plan_json.is_ok());
            if let Ok(js) = plan_json {
                let back: Result<DowngradePlan, _> = serde_json::from_str(&js);
                prop_assert_eq!(back.ok(), Some(plan));
            }
        }
    }
}
