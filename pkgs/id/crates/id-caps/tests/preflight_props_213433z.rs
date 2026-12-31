//! Property-based tests for `id_caps::preflight` (Run 213433z).
//!
//! Covers three-way pre-flight pass/fail equivalence, deterministic sorting and
//! deduplication, fail-closed uncertified scans, `NotOffered` side attribution,
//! and advisory compound-capability disclosures.

use std::collections::BTreeSet;

use id_caps::preflight::{
    CompoundDisclosure, DeclaredSide, DisagreementKind, OfferedSide, ScannedSide, Side, preflight,
};
use proptest::prelude::*;

const CAP_POOL: [&str; 6] = [
    "fs.scoped",
    "http.fetch",
    "chat.post",
    "screen.read",
    "time.now",
    "world.state",
];

const COMP_POOL: [&str; 4] = ["renderer", "audio", "net", "storage"];

fn subset_from_bits(pool: &[&str], bits: u8) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    for (idx, item) in pool.iter().enumerate() {
        if ((bits >> idx) & 1) == 1 {
            set.insert((*item).to_owned());
        }
    }
    set
}

proptest! {
    #[test]
    fn preflight_passes_iff_certified_and_subsets_hold(
        decl_bits in 0u8..64,
        scan_bits in 0u8..64,
        offer_bits in 0u8..64,
        decl_comp_bits in 0u8..16,
        offer_comp_bits in 0u8..16,
        certified in any::<bool>(),
    ) {
        let declared = DeclaredSide {
            capabilities: subset_from_bits(&CAP_POOL, decl_bits),
            components: subset_from_bits(&COMP_POOL, decl_comp_bits),
        };
        let scanned = ScannedSide {
            capabilities: subset_from_bits(&CAP_POOL, scan_bits),
            certified,
        };
        let offered = OfferedSide {
            capabilities: subset_from_bits(&CAP_POOL, offer_bits),
            components: subset_from_bits(&COMP_POOL, offer_comp_bits),
        };

        let report = preflight(&declared, &scanned, &offered);

        // Disagreements are strictly sorted and deduplicated.
        for pair in report.disagreements.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        let expected_pass = certified
            && scanned.capabilities.is_subset(&declared.capabilities)
            && scanned.capabilities.is_subset(&offered.capabilities)
            && declared.capabilities.is_subset(&offered.capabilities)
            && declared.components.is_subset(&offered.components);

        prop_assert_eq!(report.passes(), expected_pass);
        prop_assert_eq!(report.blocking().count() == 0, expected_pass);

        // Over-declaration alone is never blocking.
        for d in &report.disagreements {
            prop_assert_eq!(
                d.kind.is_blocking(),
                !matches!(d.kind, DisagreementKind::DeclaredNotScanned)
            );
        }
    }

    #[test]
    fn uncertified_scan_always_fails_closed(
        cap_bits in 0u8..64,
        comp_bits in 0u8..16,
    ) {
        let caps = subset_from_bits(&CAP_POOL, cap_bits);
        let comps = subset_from_bits(&COMP_POOL, comp_bits);

        let declared = DeclaredSide {
            capabilities: caps.clone(),
            components: comps.clone(),
        };
        let scanned = ScannedSide {
            capabilities: caps.clone(),
            certified: false,
        };
        let offered = OfferedSide {
            capabilities: caps,
            components: comps,
        };

        let report = preflight(&declared, &scanned, &offered);
        prop_assert!(!report.passes());
        prop_assert!(
            report
                .disagreements
                .iter()
                .any(|d| d.kind == DisagreementKind::ScanUncertified && d.present_on.is_none())
        );
    }

    #[test]
    fn not_offered_attributes_scanned_side_before_declared_side(
        cap_name in "[a-z][a-z0-9.]{2,14}",
        in_declared in any::<bool>(),
        in_scanned in any::<bool>(),
    ) {
        prop_assume!(in_declared || in_scanned);

        let mut decl_caps = BTreeSet::new();
        let mut scan_caps = BTreeSet::new();
        if in_declared {
            decl_caps.insert(cap_name.clone());
        }
        if in_scanned {
            scan_caps.insert(cap_name.clone());
        }

        let report = preflight(
            &DeclaredSide {
                capabilities: decl_caps,
                components: BTreeSet::new(),
            },
            &ScannedSide {
                capabilities: scan_caps,
                certified: true,
            },
            &OfferedSide::default(),
        );

        prop_assert!(!report.passes());
        let expected_side = if in_scanned {
            Side::Scanned
        } else {
            Side::Declared
        };
        let not_offered: Vec<_> = report
            .disagreements
            .iter()
            .filter(|d| d.subject == cap_name && d.kind == DisagreementKind::NotOffered)
            .collect();
        prop_assert_eq!(not_offered.len(), 1);
        prop_assert_eq!(not_offered[0].present_on, Some(expected_side));
    }

    #[test]
    fn compound_disclosure_fires_iff_fs_scoped_and_http_fetch_are_prospective_and_offered(
        decl_bits in 0u8..64,
        scan_bits in 0u8..64,
        offer_bits in 0u8..64,
        certified in any::<bool>(),
    ) {
        let declared = DeclaredSide {
            capabilities: subset_from_bits(&CAP_POOL, decl_bits),
            components: BTreeSet::new(),
        };
        let scanned = ScannedSide {
            capabilities: subset_from_bits(&CAP_POOL, scan_bits),
            certified,
        };
        let offered = OfferedSide {
            capabilities: subset_from_bits(&CAP_POOL, offer_bits),
            components: BTreeSet::new(),
        };

        let report = preflight(&declared, &scanned, &offered);
        let prospective_has = |name: &str| {
            offered.capabilities.contains(name)
                && (declared.capabilities.contains(name) || scanned.capabilities.contains(name))
        };
        let expect_disclosure = prospective_has("fs.scoped") && prospective_has("http.fetch");

        if expect_disclosure {
            prop_assert_eq!(report.disclosures.as_slice(), &[CompoundDisclosure::ScopedFsPlusHttp]);
            prop_assert_eq!(
                report.disclosures[0].code(),
                "compound.exfiltration.scoped_fs_plus_http"
            );
            prop_assert!(!report.disclosures[0].message().is_empty());
        } else {
            prop_assert!(report.disclosures.is_empty());
        }
    }

    #[test]
    fn user_scoped_fs_plus_http_message_lists_hosts_or_fallback(
        hosts in prop::collection::vec("[a-z0-9]{1,8}\\.[a-z]{2,4}", 0..=4),
    ) {
        let disc = CompoundDisclosure::UserScopedFsPlusHttp {
            http_hosts: hosts.clone(),
        };
        prop_assert_eq!(disc.code(), "compound.exfiltration.user_fs_plus_http");
        let msg = disc.message();
        if hosts.is_empty() {
            prop_assert!(msg.contains("effective HTTP grant"));
        } else {
            for host in &hosts {
                prop_assert!(msg.contains(host.as_str()));
            }
        }
    }
}
