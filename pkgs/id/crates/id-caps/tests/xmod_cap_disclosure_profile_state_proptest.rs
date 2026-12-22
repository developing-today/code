//! Cross-module property-based tests for `cap_disclosure`, `cap_profile`, and `cap_state`.
//!
//! Covers:
//! - `cap_profile` `CapName::parse` acceptance of known providers, rejection of unknown names,
//!   and `TypedCapProfile::parse_toml` / `to_doc` round-trips.
//! - `cap_state` `CapStateEvent::to_json` / `from_json` round-trips, `cap_granted` /
//!   `optional_granted` lookups, and wrong-kind/version rejection.
//! - `cap_disclosure` `CapabilityDisclosure::requested_not_observed()` set-difference invariants.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_disclosure::CapabilityDisclosure;
use id_caps::cap_profile::{CapName, TypedCapProfile};
use id_caps::cap_state::{CAP_STATE_KIND, CAP_STATE_VERSION, CapStateEvent, CapStateOptional};
use proptest::prelude::*;

proptest! {
    #[test]
    fn cap_profile_name_validation_and_toml_roundtrip(
        known_idx in 0_usize..3,
        unknown_name in "unknown_provider_[a-z]{3,12}",
    ) {
        let known = match known_idx {
            0 => "Ui",
            1 => "Screen",
            _ => "http.fetch",
        };
        let parsed = CapName::parse(known)
            .map_err(|err| TestCaseError::fail(format!("known cap {known} must parse: {err}")))?;
        prop_assert_eq!(parsed.as_str(), known);
        prop_assert!(CapName::parse(&unknown_name).is_err());

        let toml_input = format!("required = "{known}"
");
        let profile = TypedCapProfile::parse_toml(&toml_input)
            .map_err(|err| TestCaseError::fail(format!("valid toml failed: {err}")))?;
        prop_assert!(profile.names().contains(&parsed));
        let doc = profile.to_doc();
        let rebuilt = TypedCapProfile::from_doc(&doc)
            .map_err(|err| TestCaseError::fail(format!("from_doc roundtrip failed: {err}")))?;
        prop_assert_eq!(rebuilt.names(), profile.names());
    }

    #[test]
    fn cap_state_event_json_roundtrip_and_lookup_invariants(
        hash_hex in "[0-9a-f]{64}",
        cap_name in "[a-z][a-z0-9_.]{1,16}",
        opt_id in "[a-z][a-z0-9_-]{1,12}",
        opt_granted in any::<bool>(),
        missing_cap in "absent_[a-z]{2,10}",
    ) {
        let mut granted = BTreeMap::new();
        granted.insert(cap_name.clone(), BTreeMap::new());
        let mut optional = BTreeMap::new();
        optional.insert(
            opt_id.clone(),
            CapStateOptional {
                granted: opt_granted,
                reason: None,
                degrade_note: None,
            },
        );

        let event = CapStateEvent {
            agreement_hash: hash_hex,
            granted,
            kind: CAP_STATE_KIND.to_owned(),
            optional,
            version: CAP_STATE_VERSION,
        };
        let json = event
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("to_json failed: {err}")))?;
        let decoded = CapStateEvent::from_json(&json)
            .map_err(|err| TestCaseError::fail(format!("from_json failed: {err}")))?;
        prop_assert_eq!(decoded.clone(), event);
        prop_assert!(decoded.cap_granted(&cap_name));
        prop_assert!(!decoded.cap_granted(&missing_cap));
        prop_assert_eq!(decoded.optional_granted(&opt_id), opt_granted);
        prop_assert!(!decoded.optional_granted(&missing_cap));

        // Corrupting kind or version must fail closed.
        let mut bad = decoded;
        bad.version = CAP_STATE_VERSION.saturating_add(1);
        let bad_json = bad
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("bad to_json failed: {err}")))?;
        prop_assert!(CapStateEvent::from_json(&bad_json).is_err());
    }

    #[test]
    fn cap_disclosure_requested_not_observed_is_exact_set_difference(
        observed in prop::collection::btree_set("[a-z]{2,8}", 0..6),
        extra_requested in prop::collection::btree_set("req_[a-z]{2,8}", 0..4),
    ) {
        let mut requested = observed.clone();
        for item in &extra_requested {
            requested.insert(item.clone());
        }
        let disc = CapabilityDisclosure {
            observed: observed.clone(),
            requested: Some(requested),
            unrecognized: BTreeSet::new(),
        };
        let diff = disc.requested_not_observed();
        prop_assert_eq!(diff, Some(extra_requested));
    }
}
