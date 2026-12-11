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
        UsedCaps::new(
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
