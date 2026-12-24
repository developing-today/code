//! Property-based tests for `cap_agreement`, `used_caps`, and `mcp_gateway`.
//!
//! Covers `SessionCapabilityAgreement` canonical hashing/tamper detection &
//! `SessionCapInspection` fail-closed verification, `UsedCaps` record round-trip
//! and purity/declared pairing invariants, and `mcp_gateway::alias_for`
//! normalization properties (`Refs #20785`, `Refs #4403`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_agreement::{
    AgreementVerificationError, InspectionError, SESSION_AGREEMENT_SCHEMA_VERSION,
    SessionCapInspection, SessionCapabilityAgreement,
};
use id_caps::cap_expr::NarrowedCapGrant;
use id_caps::mcp_gateway::{
    ATTACH_TOOL, DETACH_TOOL, NAV_TOOL, PROTOCOL_VERSIONS, STATUS_TOOL, alias_for,
};
use id_caps::used_caps::UsedCaps;
use proptest::prelude::*;

const KNOWN_CAPS: &[&str] = &[
    "time.now",
    "random.u64",
    "players.list",
    "chat.say",
    "kv.get",
    "world.info",
    "layout.self",
    "embed.slot",
];

fn known_cap_subset() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(prop::sample::select(KNOWN_CAPS), 0..=6)
        .prop_map(|s| s.into_iter().map(str::to_owned).collect())
}

fn build_agreement(
    world_id: String,
    release_digest: String,
    client_platform: String,
    granted_caps: &BTreeSet<String>,
    agreed_at_seq: u64,
    outcome_digest: [u8; 32],
) -> SessionCapabilityAgreement {
    let granted: BTreeMap<String, NarrowedCapGrant> = granted_caps
        .iter()
        .map(|name| {
            (
                name.clone(),
                NarrowedCapGrant {
                    cap: name.clone(),
                    params: BTreeMap::new(),
                },
            )
        })
        .collect();
    let mut agreement = SessionCapabilityAgreement {
        schema_version: SESSION_AGREEMENT_SCHEMA_VERSION,
        world_id,
        release_digest,
        client_platform,
        granted,
        optional_status: Vec::new(),
        active_specializations: Vec::new(),
        server_bundle_hash: None,
        agreed_at_seq,
        outcome_digest,
        agreement_hash: [0_u8; 32],
    };
    agreement.agreement_hash = agreement.compute_hash();
    agreement
}

proptest! {
    #[test]
    fn session_agreement_integrity_peer_match_and_inspection(
        world_id in "[a-z0-9_-]{3,12}",
        release_digest in "[a-f0-9]{8,16}",
        client_platform in "[a-z-]{3,12}",
        granted_caps in known_cap_subset(),
        invoked_caps in known_cap_subset(),
        seq in any::<u64>(),
        outcome_digest in any::<[u8; 32]>(),
    ) {
        let agreement = build_agreement(
            world_id,
            release_digest,
            client_platform,
            &granted_caps,
            seq,
            outcome_digest,
        );
        prop_assert_eq!(agreement.verify_integrity(), Ok(()));
        prop_assert_eq!(agreement.matches_peer(&agreement), Ok(()));
        prop_assert_eq!(agreement.agreement_hash_hex().len(), 64);

        // Mutating agreement_hash fails integrity verification.
        let mut tampered = agreement.clone();
        tampered.agreement_hash[0] ^= 0xff;
        prop_assert!(matches!(
            tampered.verify_integrity(),
            Err(AgreementVerificationError::DigestMismatch { .. })
        ), "expected AgreementVerificationError");

        // SessionCapInspection fails closed iff any invoked cap is absent from granted.
        let invocation_counts: BTreeMap<String, u64> = invoked_caps
            .iter()
            .map(|c| (c.clone(), 1_u64))
            .collect();
        let inspection = SessionCapInspection {
            agreement,
            invocation_counts,
        };
        let unexpected: BTreeSet<String> = invoked_caps.difference(&granted_caps).cloned().collect();
        if unexpected.is_empty() {
            prop_assert_eq!(inspection.verify(), Ok(()));
        } else {
            prop_assert!(matches!(
                inspection.verify(),
                Err(InspectionError::UngrantedCapabilityInvoked { .. })
            ), "expected InspectionError");
        }
    }

    #[test]
    fn used_caps_record_roundtrip_and_pairing(
        used in known_cap_subset(),
        declared in known_cap_subset(),
        certified in any::<bool>(),
        partial in any::<bool>(),
        subject in "[a-z0-9/_-]{3,16}",
    ) {
        // Uncertified constructor succeeds for valid catalog sets; certified=true is refused.
        let mut entry_points = BTreeSet::new();
        entry_points.insert("main".to_owned());
        prop_assert!(UsedCaps::new(used.clone(), true, entry_points.clone(), partial, BTreeSet::new()).is_err());

        // Persisted-record boundary round-trips cleanly.
        let record_json = serde_json::json!({
            "v": 1,
            "subject": subject.clone(),
            "used": used,
            "certified": certified,
            "entry_points": ["main"],
            "scope": if partial { "partial" } else { "whole-world" },
            "unreachable_refs": [],
        });
        let parsed_record = UsedCaps::parse_record(&record_json.to_string());
        if certified && partial {
            // Current contract: a partial-scope record cannot be certified.
            prop_assert!(parsed_record.is_err());
            return Ok(());
        }
        let (parsed_subject, caps) = parsed_record
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(parsed_subject, subject.clone());
        prop_assert_eq!(caps.certified(), certified);
        prop_assert_eq!(caps.partial(), partial);

        let serialized = caps.to_record_string(&subject);
        let (re_subject, re_caps) = UsedCaps::parse_record(&serialized)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(re_subject, subject);
        prop_assert_eq!(re_caps.used(), caps.used());
        prop_assert_eq!(re_caps.certified(), caps.certified());

        // Purity partition covers all used caps disjointly.
        let partition = caps.partition_by_purity();
        prop_assert!(partition.used_pure.is_disjoint(&partition.used_impure));
        let union_len = partition.used_pure.len() + partition.used_impure.len();
        prop_assert_eq!(union_len, caps.used().len());
        prop_assert_eq!(caps.is_certified_pure(), certified && partition.used_impure.is_empty());

        // Pairing with declared matches set differences.
        let pairing = caps.pair_with_declared(&declared);
        let expected_under: BTreeSet<String> = caps.used().difference(&declared).cloned().collect();
        prop_assert_eq!(pairing.under_declared, expected_under);
        if certified {
            let expected_over: BTreeSet<String> = declared.difference(caps.used()).cloned().collect();
            prop_assert_eq!(pairing.over_declared, Some(expected_over));
        } else {
            prop_assert_eq!(pairing.over_declared, None);
        }
    }

    #[test]
    fn mcp_gateway_alias_and_constants_invariants(target in "[ -~]{0,40}") {
        let alias = alias_for(&target);
        prop_assert!(!alias.is_empty());
        prop_assert!(alias.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
        prop_assert_eq!(alias_for(&target), alias);

        prop_assert!(!PROTOCOL_VERSIONS.is_empty());
        prop_assert!(!ATTACH_TOOL.is_empty());
        prop_assert!(!DETACH_TOOL.is_empty());
        prop_assert!(!STATUS_TOOL.is_empty());
        prop_assert!(!NAV_TOOL.is_empty());
    }
}
