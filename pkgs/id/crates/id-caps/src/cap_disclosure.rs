//! Requested/derived capability disclosure fragment (#22045).
//!
//! This is not a grant or a complete release registry record. Only a certified
//! whole-program scan may populate authoritative `discovered_used.caps`.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::used_caps::UsedCaps;
use crate::world_caps::is_known;

/// Invalid requested names or certified usage outside the author's declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DisclosureError {
    /// Names absent from the provider catalog.
    UnknownRequested(BTreeSet<String>),
    /// Certified reachable capabilities the author did not request.
    UndeclaredUsage(BTreeSet<String>),
}

impl DisclosureError {
    /// Stable lowercase diagnostic code for this disclosure error.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::UnknownRequested(_) => "unknown_requested",
            Self::UndeclaredUsage(_) => "undeclared_usage",
        }
    }
}

/// Serialize-only fragment: callers cannot invent a certified used set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CapabilityDisclosure {
    requested: Requested,
    discovered_used: Discovered,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct Requested {
    caps: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Discovered {
    Certified {
        caps: BTreeSet<String>,
    },
    NotCertified {
        reason: String,
        partial: PartialUsage,
    },
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct PartialUsage {
    non_authoritative: bool,
    caps: BTreeSet<String>,
}

impl CapabilityDisclosure {
    /// Capability names declared as requested by the manifest.
    #[must_use]
    pub const fn requested_caps(&self) -> &BTreeSet<String> {
        &self.requested.caps
    }

    /// Whether the discovered capability usage comes from a certified whole-program scan.
    #[must_use]
    pub const fn is_certified(&self) -> bool {
        matches!(self.discovered_used, Discovered::Certified { .. })
    }

    /// Whether capability usage analysis is absent (`unknown`).
    #[must_use]
    pub const fn is_unknown(&self) -> bool {
        matches!(self.discovered_used, Discovered::Unknown)
    }

    /// Authoritative discovered capability set if and only if the scan is certified.
    #[must_use]
    pub const fn certified_used(&self) -> Option<&BTreeSet<String>> {
        match &self.discovered_used {
            Discovered::Certified { caps } => Some(caps),
            Discovered::NotCertified { .. } | Discovered::Unknown => None,
        }
    }

    /// Stable snake_case state name (`"certified"`, `"not_certified"`, or `"unknown"`).
    #[must_use]
    pub const fn state_name(&self) -> &'static str {
        match self.discovered_used {
            Discovered::Certified { .. } => "certified",
            Discovered::NotCertified { .. } => "not_certified",
            Discovered::Unknown => "unknown",
        }
    }

    /// Names requested by the manifest but not observed in a certified scan.
    ///
    /// Unknown and uncertified analyses return `None`, never an empty result
    /// that could be mistaken for complete analysis. This is audit evidence
    /// only: it does not remove requests, change grants, or imply a capability
    /// cannot be used by a different build.
    #[must_use]
    pub fn requested_not_observed(&self) -> Option<BTreeSet<String>> {
        let Discovered::Certified { caps } = &self.discovered_used else {
            return None;
        };
        Some(self.requested.caps.difference(caps).cloned().collect())
    }

    /// Pair a declaration with a scanner result. Missing analysis is unknown,
    /// not certified-empty. This does not check grants, ceilings or identity;
    /// the caller must bind both inputs to the same release before admission.
    pub fn from_scan(
        requested: BTreeSet<String>,
        scan: Option<&UsedCaps>,
    ) -> Result<Self, DisclosureError> {
        let unknown = requested
            .iter()
            .filter(|name| !is_known(name))
            .cloned()
            .collect::<BTreeSet<_>>();
        if !unknown.is_empty() {
            return Err(DisclosureError::UnknownRequested(unknown));
        }
        let discovered_used = match scan {
            None => Discovered::Unknown,
            Some(scan) if scan.certified() => {
                let extra = scan
                    .used()
                    .difference(&requested)
                    .cloned()
                    .collect::<BTreeSet<_>>();
                if !extra.is_empty() {
                    return Err(DisclosureError::UndeclaredUsage(extra));
                }
                Discovered::Certified {
                    caps: scan.used().clone(),
                }
            }
            Some(scan) => Discovered::NotCertified {
                reason: if scan.partial() {
                    "partial_scope"
                } else {
                    "uncertified_analysis"
                }
                .to_owned(),
                partial: PartialUsage {
                    non_authoritative: true,
                    caps: scan.used().clone(),
                },
            },
        };
        Ok(Self {
            requested: Requested { caps: requested },
            discovered_used,
        })
    }
}

/// Identity of a release and the exact program artifact it contains.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReleaseAuditTarget {
    /// BLAKE3 digest of the release record.
    pub release: [u8; 32],
    /// BLAKE3 digest of the program bytes scanned.
    pub program: [u8; 32],
}

/// A scan and the caller-verified identities associated with it.
#[derive(Clone, Copy, Debug)]
pub struct BoundCapabilityScan<'a> {
    /// Release and program the analyzer ran against.
    pub target: ReleaseAuditTarget,
    /// BLAKE3 digest of the analyzer and configuration artifact.
    pub analyzer: [u8; 32],
    /// Derived capability evidence.
    pub used: &'a UsedCaps,
}

/// Why a release-specific audit report could not be assembled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReleaseDisclosureError {
    /// The supplied scan was for another release or program.
    TargetMismatch,
    /// The requested or discovered capability names failed validation.
    Disclosure(DisclosureError),
}

impl ReleaseDisclosureError {
    /// Stable lowercase diagnostic code for this release disclosure error.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::TargetMismatch => "target_mismatch",
            Self::Disclosure(err) => err.code(),
        }
    }
}

/// Serialize-only audit envelope. This matches provided digests but does not
/// authenticate the caller, verify signatures, or admit capabilities.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReleaseCapabilityDisclosure {
    format: &'static str,
    release_blake3: String,
    program_blake3: String,
    analyzer_blake3: Option<String>,
    disclosure: CapabilityDisclosure,
}

impl ReleaseCapabilityDisclosure {
    /// Audit envelope format identifier (`"id.release-capability-audit.v1"`).
    #[must_use]
    pub const fn format_name(&self) -> &'static str {
        self.format
    }

    /// Hex-encoded BLAKE3 digest of the audited release record.
    #[must_use]
    pub fn release_blake3(&self) -> &str {
        &self.release_blake3
    }

    /// Hex-encoded BLAKE3 digest of the audited program artifact.
    #[must_use]
    pub fn program_blake3(&self) -> &str {
        &self.program_blake3
    }

    /// Hex-encoded BLAKE3 digest of the analyzer artifact when a bound scan was supplied.
    #[must_use]
    pub fn analyzer_blake3(&self) -> Option<&str> {
        self.analyzer_blake3.as_deref()
    }

    /// Underlying capability disclosure fragment.
    #[must_use]
    pub const fn disclosure(&self) -> &CapabilityDisclosure {
        &self.disclosure
    }

    /// Bind a requested set to optional analysis for the same release and
    /// program. A missing scan stays unknown, with no analyzer attributed.
    ///
    /// # Errors
    /// Refuses a mismatched scan first, then applies the ordinary capability
    /// disclosure checks. The caller must validate provenance before use.
    pub fn from_bound_scan(
        target: ReleaseAuditTarget,
        requested: BTreeSet<String>,
        scan: Option<BoundCapabilityScan<'_>>,
    ) -> Result<Self, ReleaseDisclosureError> {
        if scan.is_some_and(|scan| scan.target != target) {
            return Err(ReleaseDisclosureError::TargetMismatch);
        }
        let hex = |digest| blake3::Hash::from_bytes(digest).to_hex().to_string();
        Ok(Self {
            format: "id.release-capability-audit.v1",
            release_blake3: hex(target.release),
            program_blake3: hex(target.program),
            analyzer_blake3: scan.map(|scan| hex(scan.analyzer)),
            disclosure: CapabilityDisclosure::from_scan(requested, scan.map(|scan| scan.used))
                .map_err(ReleaseDisclosureError::Disclosure)?,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::world_caps::UNKNOWN_CAP_USAGE_KEY;
    use proptest::prelude::*;

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn scan(names: BTreeSet<String>, certified: bool, partial: bool) -> UsedCaps {
        UsedCaps::new_analyzer(
            names,
            certified,
            set(&["Main.main"]),
            partial,
            BTreeSet::new(),
        )
        .unwrap()
    }

    // Oracle: design §4.2 reserves [] for certified-empty; other states lack caps.
    #[test]
    fn test_unknown_is_not_certified_empty() {
        let missing = CapabilityDisclosure::from_scan(BTreeSet::new(), None).unwrap();
        let empty = scan(BTreeSet::new(), true, false);
        let certified = CapabilityDisclosure::from_scan(BTreeSet::new(), Some(&empty)).unwrap();
        assert_eq!(
            serde_json::to_value(missing).unwrap()["discovered_used"],
            serde_json::json!({"state":"unknown"})
        );
        assert_eq!(
            serde_json::to_value(certified).unwrap()["discovered_used"],
            serde_json::json!({"state":"certified", "caps":[]})
        );
    }

    #[test]
    fn requested_not_observed_requires_certified_analysis() {
        let requested = set(&["time.now", "chat.say"]);
        let partial = scan(set(&["time.now"]), false, true);
        let used = scan(set(&["time.now"]), true, false);
        let all = scan(requested.clone(), true, false);
        let empty = scan(BTreeSet::new(), true, false);

        for missing_or_partial in [None, Some(&partial)] {
            let disclosure =
                CapabilityDisclosure::from_scan(requested.clone(), missing_or_partial).unwrap();
            assert_eq!(disclosure.requested_not_observed(), None);
        }
        for (derived, remaining) in [
            (&used, set(&["chat.say"])),
            (&all, BTreeSet::new()),
            (&empty, requested.clone()),
        ] {
            let disclosure =
                CapabilityDisclosure::from_scan(requested.clone(), Some(derived)).unwrap();
            assert_eq!(disclosure.requested_not_observed(), Some(remaining));
            assert_eq!(
                serde_json::to_value(disclosure).unwrap()["requested"]["caps"],
                serde_json::to_value(&requested).unwrap(),
            );
        }
    }

    #[test]
    fn release_audit_preserves_unknown_and_records_exact_scan_provenance() {
        let target = ReleaseAuditTarget {
            release: [1; 32],
            program: [2; 32],
        };
        let missing =
            ReleaseCapabilityDisclosure::from_bound_scan(target, BTreeSet::new(), None).unwrap();
        let value = serde_json::to_value(missing).unwrap();
        assert_eq!(value["format"], "id.release-capability-audit.v1");
        assert_eq!(value["release_blake3"], "01".repeat(32));
        assert_eq!(value["program_blake3"], "02".repeat(32));
        assert!(value["analyzer_blake3"].is_null());
        assert_eq!(
            value["disclosure"]["discovered_used"],
            serde_json::json!({"state":"unknown"})
        );

        let derived = scan(set(&["time.now"]), true, false);
        let bound = BoundCapabilityScan {
            target,
            analyzer: [3; 32],
            used: &derived,
        };
        let report =
            ReleaseCapabilityDisclosure::from_bound_scan(target, set(&["time.now"]), Some(bound))
                .unwrap();
        let value = serde_json::to_value(report).unwrap();
        assert_eq!(value["analyzer_blake3"], "03".repeat(32));
        assert_eq!(
            value["disclosure"]["discovered_used"],
            serde_json::json!({"state":"certified","caps":["time.now"]}),
        );
    }

    #[test]
    fn release_audit_rejects_a_different_release_or_program() {
        let target = ReleaseAuditTarget {
            release: [1; 32],
            program: [2; 32],
        };
        let derived = scan(set(&["time.now"]), true, false);
        for mismatched in [
            ReleaseAuditTarget {
                release: [9; 32],
                ..target
            },
            ReleaseAuditTarget {
                program: [9; 32],
                ..target
            },
        ] {
            let bound = BoundCapabilityScan {
                target: mismatched,
                analyzer: [3; 32],
                used: &derived,
            };
            assert_eq!(
                ReleaseCapabilityDisclosure::from_bound_scan(
                    target,
                    set(&["time.now"]),
                    Some(bound)
                ),
                Err(ReleaseDisclosureError::TargetMismatch),
            );
        }
    }

    // Oracle: partial/dynamic scans never publish an authoritative caps field.
    #[test]
    fn test_uncertified_diagnostics_are_non_authoritative() {
        for (names, partial) in [
            (set(&["time.now"]), true),
            (set(&[UNKNOWN_CAP_USAGE_KEY, "time.now"]), false),
        ] {
            let derived = scan(names.clone(), false, partial);
            let record =
                CapabilityDisclosure::from_scan(set(&["time.now"]), Some(&derived)).unwrap();
            let value = serde_json::to_value(record).unwrap();
            let used = &value["discovered_used"];
            assert_eq!(used["state"], "not_certified");
            assert!(used.get("caps").is_none());
            assert_eq!(used["partial"]["non_authoritative"], true);
            assert_eq!(
                used["partial"]["caps"],
                serde_json::to_value(names).unwrap()
            );
            assert!(
                used["reason"]
                    .as_str()
                    .is_some_and(|reason| !reason.is_empty())
            );
        }
    }

    // Oracle: the requested namespace is the catalog, not arbitrary strings.
    #[test]
    fn test_unknown_requested_names_rejected() {
        assert_eq!(
            CapabilityDisclosure::from_scan(set(&["not.a.capability"]), None),
            Err(DisclosureError::UnknownRequested(set(&[
                "not.a.capability"
            ])))
        );
    }

    #[test]
    fn disclosure_introspection_and_error_codes() {
        let req = set(&["time.now", "chat.say"]);
        let unknown = CapabilityDisclosure::from_scan(req.clone(), None).unwrap();
        assert_eq!(unknown.requested_caps(), &req);
        assert!(unknown.is_unknown());
        assert!(!unknown.is_certified());
        assert_eq!(unknown.certified_used(), None);
        assert_eq!(unknown.state_name(), "unknown");

        let partial_scan = scan(set(&["time.now"]), false, true);
        let uncertified =
            CapabilityDisclosure::from_scan(req.clone(), Some(&partial_scan)).unwrap();
        assert!(!uncertified.is_unknown());
        assert!(!uncertified.is_certified());
        assert_eq!(uncertified.certified_used(), None);
        assert_eq!(uncertified.state_name(), "not_certified");

        let cert_scan = scan(set(&["time.now"]), true, false);
        let certified = CapabilityDisclosure::from_scan(req.clone(), Some(&cert_scan)).unwrap();
        assert!(certified.is_certified());
        assert!(!certified.is_unknown());
        assert_eq!(certified.certified_used(), Some(&set(&["time.now"])));
        assert_eq!(certified.state_name(), "certified");

        let target = ReleaseAuditTarget {
            release: [0x11; 32],
            program: [0x22; 32],
        };
        let bound = BoundCapabilityScan {
            target,
            analyzer: [0x33; 32],
            used: &cert_scan,
        };
        let release_report =
            ReleaseCapabilityDisclosure::from_bound_scan(target, req, Some(bound)).unwrap();
        assert_eq!(
            release_report.format_name(),
            "id.release-capability-audit.v1"
        );
        assert_eq!(release_report.release_blake3(), "11".repeat(32));
        assert_eq!(release_report.program_blake3(), "22".repeat(32));
        assert_eq!(
            release_report.analyzer_blake3(),
            Some("33".repeat(32).as_str())
        );
        assert!(release_report.disclosure().is_certified());

        assert_eq!(
            DisclosureError::UnknownRequested(BTreeSet::new()).code(),
            "unknown_requested"
        );
        assert_eq!(
            DisclosureError::UndeclaredUsage(BTreeSet::new()).code(),
            "undeclared_usage"
        );
        assert_eq!(
            ReleaseDisclosureError::TargetMismatch.code(),
            "target_mismatch"
        );
        assert_eq!(
            ReleaseDisclosureError::Disclosure(DisclosureError::UndeclaredUsage(BTreeSet::new()))
                .code(),
            "undeclared_usage"
        );
    }

    proptest! {
        // Oracle: elementary set difference (§3 invariant used ⊆ requested).
        #[test]
        fn test_certified_subset_and_exact_difference(request_bits in any::<u8>(), used_bits in any::<u8>()) {
            let names = ["time.now", "chat.say", "records.read", "random.u64"];
            let select = |bits: u8| names.iter().enumerate().filter(|(i, _)| bits & (1 << i) != 0).map(|(_, name)| (*name).to_owned()).collect::<BTreeSet<_>>();
            let requested = select(request_bits);
            let used = select(used_bits);
            let extra = used.difference(&requested).cloned().collect::<BTreeSet<_>>();
            let derived = scan(used.clone(), true, false);
            let result = CapabilityDisclosure::from_scan(requested.clone(), Some(&derived));
            if extra.is_empty() {
                let value = serde_json::to_value(result.unwrap()).unwrap();
                prop_assert_eq!(&value["requested"]["caps"], &serde_json::to_value(requested).unwrap());
                prop_assert_eq!(&value["discovered_used"]["caps"], &serde_json::to_value(used).unwrap());
            } else {
                prop_assert_eq!(result, Err(DisclosureError::UndeclaredUsage(extra)));
            }
        }
    }
}
