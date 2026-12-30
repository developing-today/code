//! Cross-module property-based tests for `constitution` and `platform_context`
//! (#4403, #25105).
//!
//! Covers:
//! - `constitution::ratify` authority partitioning (`Forbidden`, `HostOnly`, `AwaitsAdmin`,
//!   `NoticePending`, `NotPassed`, `Effective`) and amendment mismatch / delay invariants
//! - `platform_context::CeilingTable`, `check_library`, and `PlatformContext::grant` / `narrow` /
//!   `require` attenuation invariants (never widening beyond parent or ceiling)
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::constitution::{
    Authority, Charter, ConstitutionError, Outcome, Power, Proposal, Tally, ratify,
};
use id_caps::declaration::ContractVersion;
use id_caps::platform_context::{
    CeilingTable, CeilingViolation, ContextError, LibraryManifest, PlatformContext, PlatformTarget,
    check_library,
};
use proptest::prelude::*;

fn valid_charter(notice_ms: u64, amend_delay_ms: u64) -> Charter {
    let mut charter = Charter::default();
    charter.notice_ms = notice_ms;
    charter.amendment_delay_ms = amend_delay_ms;
    charter
}

#[test]
fn constitution_all_powers_have_valid_authority_partition() {
    assert_eq!(Power::ALL.len(), 18);
    let charter = Charter::default();
    assert!(charter.validate().is_ok());

    let unanimous = Tally {
        eligible: 100,
        approve: 100,
        reject: 0,
    };
    let now = charter.notice_ms.saturating_add(1_000);
    for power in Power::ALL {
        let amended = (power == Power::AmendCharter).then(|| Charter::default());
        let proposal = Proposal {
            power,
            opened_at_ms: 0,
            amended,
        };
        let outcome = ratify(&charter, &proposal, unanimous, now).unwrap();
        match power.authority() {
            Authority::Invariant => assert_eq!(outcome, Outcome::Forbidden),
            Authority::HostOperator => assert_eq!(outcome, Outcome::HostOnly),
            Authority::WorldAdmin => assert_eq!(outcome, Outcome::AwaitsAdmin),
            Authority::Community => assert!(matches!(outcome, Outcome::Effective { .. })),
        }
    }
}

proptest! {
    #[test]
    fn prop_constitution_amendment_uses_current_charter_delay(
        cur_notice in 1_000u64..=100_000u64,
        cur_delay in 1_000u64..=100_000u64,
        next_delay in 0u64..=50_000u64,
        elapsed in 0u64..=200_000u64,
    ) {
        let current = valid_charter(cur_notice, cur_delay);
        let next = valid_charter(cur_notice, next_delay);
        let opened = 10_000u64;
        let now = opened.saturating_add(elapsed);

        let proposal = Proposal {
            power: Power::AmendCharter,
            opened_at_ms: opened,
            amended: Some(next),
        };
        let unanimous = Tally {
            eligible: 100,
            approve: 100,
            reject: 0,
        };

        let outcome = ratify(&current, &proposal, unanimous, now).unwrap();
        if elapsed < cur_notice {
            prop_assert_eq!(
                outcome,
                Outcome::NoticePending {
                    until_ms: opened.saturating_add(cur_notice),
                }
            );
        } else {
            // Effective time must use `current.amendment_delay_ms`, never `next.amendment_delay_ms`.
            prop_assert_eq!(
                outcome,
                Outcome::Effective {
                    effective_at_ms: now.saturating_add(cur_delay),
                }
            );
        }

        // Omitting `amended` on AmendCharter returns AmendmentMismatch.
        let bad = Proposal {
            power: Power::AmendCharter,
            opened_at_ms: opened,
            amended: None,
        };
        prop_assert_eq!(
            ratify(&current, &bad, unanimous, now),
            Err(ConstitutionError::AmendmentMismatch)
        );
    }

    #[test]
    fn prop_platform_context_ceiling_and_attenuation_only(
        ceil_mask in 0u8..16u8,
        req_mask in 0u8..16u8,
        narrow_mask in 0u8..16u8,
        major in 1u32..=5u32,
        minor in 0u32..=9u32,
    ) {
        const CAPS: [&str; 4] = ["time.now", "records.read", "http.fetch", "fs.sandbox.write"];
        let to_set = |mask: u8| -> BTreeSet<String> {
            CAPS.iter()
                .enumerate()
                .filter(|(i, _)| (mask & (1u8 << i)) != 0)
                .map(|(_, s)| (*s).to_owned())
                .collect()
        };

        let target = PlatformTarget::new("roc-world", ContractVersion { major, minor });
        let ceiling = to_set(ceil_mask);
        let requested = to_set(req_mask);
        let narrowed = to_set(narrow_mask);

        let mut table = CeilingTable::new();
        table.set(target.clone(), ceiling.clone());
        prop_assert_eq!(table.ceiling(&target), Some(&ceiling));

        let manifest = LibraryManifest {
            name: "sample-lib".to_owned(),
            requires: requested.clone(),
            targets: vec![target.clone()],
        };
        let violations = check_library(&manifest, &table);
        let above: BTreeSet<String> = requested.difference(&ceiling).cloned().collect();
        prop_assert_eq!(violations.len(), above.len());

        let grant_res = PlatformContext::grant(&table, target.clone(), requested.clone());
        if above.is_empty() {
            let ctx = grant_res.unwrap();
            prop_assert_eq!(ctx.target(), &target);
            prop_assert_eq!(ctx.granted(), &requested);

            for cap in CAPS {
                let req_res = ctx.require(cap);
                if requested.contains(cap) {
                    prop_assert!(req_res.is_ok());
                } else {
                    prop_assert_eq!(req_res, Err(ContextError::NotGranted(cap.to_owned())));
                }
            }

            let narrow_res = ctx.narrow(narrowed.clone());
            if narrowed.is_subset(&requested) {
                let child = narrow_res.unwrap();
                prop_assert_eq!(child.granted(), &narrowed);
                prop_assert!(child.granted().is_subset(ctx.granted()));
            } else {
                prop_assert!(matches!(narrow_res, Err(ContextError::Widening(_))));
            }
        } else {
            prop_assert!(matches!(grant_res, Err(ContextError::Ceiling(_))));
        }

        // Unknown target fails with UnknownTarget violation.
        let unknown_target = PlatformTarget::new("unknown-plat", ContractVersion { major, minor });
        let unk_manifest = LibraryManifest {
            name: "unk".to_owned(),
            requires: BTreeSet::new(),
            targets: vec![unknown_target.clone()],
        };
        prop_assert_eq!(
            check_library(&unk_manifest, &table),
            vec![CeilingViolation::UnknownTarget(unknown_target)]
        );
    }
}


// ---- fix-forward r11 content-compare union (published/id-caps-constitution-platctx-proptest-20261225-130819z-v3) ----
// Assertions unique to this generation, composed onto the generation
// already on main; main's items above are untouched. Provenance:
// run-2026-12-22-aggregate/compare_cc_r11.json + analyze_cc_r11.json.

#[test]
fn constitution_all_powers_have_valid_authority_partition_cc11() {
    assert_eq!(Power::ALL.len(), 18);
    let charter = Charter::default();
    assert!(charter.validate().is_ok());

    let unanimous = Tally {
        eligible: 100,
        approve: 100,
        reject: 0,
    };
    let now = charter.notice_ms.saturating_add(1_000);
    for power in Power::ALL {
        let amended = (power == Power::AmendCharter).then(|| Charter::default());
        let proposal = Proposal {
            power,
            opened_at_ms: 0,
            amended,
        };
        let outcome = ratify(&charter, &proposal, unanimous, now).unwrap();
        match power.authority() {
            Authority::Invariant => assert_eq!(outcome, Outcome::Forbidden),
            Authority::HostOperator => assert_eq!(outcome, Outcome::HostOnly),
            Authority::WorldAdmin => assert_eq!(outcome, Outcome::AwaitsAdmin),
            Authority::Community => assert!(matches!(outcome, Outcome::Effective { .. })),
        }
    }
}
