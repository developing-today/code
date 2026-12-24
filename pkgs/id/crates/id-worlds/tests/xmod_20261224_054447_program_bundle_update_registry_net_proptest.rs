//! Cross-module property tests for `program_bundle`, `program_update`,
//! and `program_registry_net` (`id-worlds` audit batch `20261224-054447`).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    BUNDLE_MAGIC, ProgramBundle, ProgramSpec, export, fork,
};
use id_worlds::program_registry_net::{
    MAX_BUNDLE_FILE_BYTES, MAX_LIST_RECORDS, REGISTRY_ALPN, RegistryRequest, RegistryResponse,
};
use id_worlds::program_update::{
    EnvelopeBreach, MigrationProbe, NO_CHANGELOG, RequiredCapabilities, UpdateDecision,
    UpdateRefusal, check_line, decide_update, discover, updated_install_record,
};
use id_worlds::world::InstallPolicy;
use proptest::prelude::*;

fn prog_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,18}"
}

fn export_bundle(
    key: &SigningKey,
    name: &str,
    version: u64,
    payload: Vec<u8>,
) -> Result<ProgramBundle, TestCaseError> {
    let spec = ProgramSpec {
        name,
        version,
        licence: Some("MIT"),
        description: Some("xmod bundle update net test"),
        categories: &["tool"],
        http_fetch_sources: &[],
        level: None,
    };
    export(payload, spec, key)
        .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_bundle_export_decode_and_tracking_update_applies(
        seed in any::<[u8; 32]>(),
        name in prog_name_strategy(),
        v1 in 1u64..500,
        delta in 1u64..100,
        p1 in prop::collection::vec(any::<u8>(), 1..96),
        p2 in prop::collection::vec(any::<u8>(), 1..96),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let b1 = export_bundle(&key, &name, v1, p1)?;
        let b2 = export_bundle(&key, &name, v1 + delta, p2)?;

        let encoded = b2.to_bytes();
        prop_assert!(encoded.starts_with(BUNDLE_MAGIC));
        let decoded = ProgramBundle::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(decoded.identity(), b2.identity());

        let mut installed = b1.provenance();
        installed.policy = InstallPolicy::Tracking;

        let rec2 = decoded.record();
        let found = discover(&installed, std::slice::from_ref(&rec2));
        prop_assert!(found.unverified.is_empty());
        prop_assert_eq!(found.candidates, vec![decoded.identity()]);

        let caps = BTreeSet::from(["world.read".to_owned()]);
        let req = RequiredCapabilities {
            installed: &caps,
            candidate: &caps,
        };
        let decision = decide_update(&installed, decoded.manifest(), req, &MigrationProbe::Passed)
            .map_err(|err| TestCaseError::fail(format!("decide_update failed: {err}")))?;
        match decision {
            UpdateDecision::Applies(summary) => {
                prop_assert_eq!(summary.from, b1.identity());
                prop_assert_eq!(summary.to, decoded.identity());
                prop_assert!(summary.breaches.is_empty());
                prop_assert_eq!(summary.policy, InstallPolicy::Tracking);
                prop_assert_eq!(summary.changelog, NO_CHANGELOG);
            }
            UpdateDecision::ApprovalRequired(other) => {
                return Err(TestCaseError::fail(format!(
                    "expected Applies, got ApprovalRequired({other:?})"
                )));
            }
        }

        let after = updated_install_record(&installed, &decoded);
        prop_assert_eq!(after.program, decoded.identity());
        prop_assert_eq!(after.policy, InstallPolicy::Tracking);
    }

    #[test]
    fn prop_pinned_or_envelope_breach_requires_approval(
        seed in any::<[u8; 32]>(),
        name in prog_name_strategy(),
        v1 in 1u64..500,
        delta in 1u64..100,
        extra_cap in "[a-z][a-z0-9._]{2,16}",
        reason in "[a-z0-9 ]{3,24}",
    ) {
        let key = SigningKey::from_bytes(&seed);
        let b1 = export_bundle(&key, &name, v1, b"v1".to_vec())?;
        let b2 = export_bundle(&key, &name, v1 + delta, b"v2".to_vec())?;

        let mut pinned = b1.provenance();
        pinned.policy = InstallPolicy::Pinned;
        let base_caps = BTreeSet::new();
        let clean_req = RequiredCapabilities {
            installed: &base_caps,
            candidate: &base_caps,
        };
        let pinned_dec = decide_update(&pinned, b2.manifest(), clean_req, &MigrationProbe::Passed)
            .map_err(|err| TestCaseError::fail(format!("pinned decide: {err}")))?;
        prop_assert!(matches!(pinned_dec, UpdateDecision::ApprovalRequired(_)));
        prop_assert!(pinned_dec.summary().breaches.is_empty());

        let mut tracking = b1.provenance();
        tracking.policy = InstallPolicy::Tracking;
        let widened_caps = BTreeSet::from([extra_cap.clone()]);
        let widened_req = RequiredCapabilities {
            installed: &base_caps,
            candidate: &widened_caps,
        };
        let breach_dec = decide_update(
            &tracking,
            b2.manifest(),
            widened_req,
            &MigrationProbe::Failed(reason.clone()),
        )
        .map_err(|err| TestCaseError::fail(format!("breach decide: {err}")))?;
        match breach_dec {
            UpdateDecision::ApprovalRequired(summary) => {
                prop_assert_eq!(summary.breaches.len(), 2);
                prop_assert!(summary.breaches.iter().any(|b| {
                    matches!(b, EnvelopeBreach::CapabilitiesWidened { added } if added.contains(&extra_cap))
                }), "expected CapabilitiesWidened");
                prop_assert!(summary.breaches.iter().any(|b| {
                    matches!(b, EnvelopeBreach::MigrationFailed { reason: r } if r == &reason)
                }), "expected MigrationFailed");
            }
            UpdateDecision::Applies(other) => {
                return Err(TestCaseError::fail(format!(
                    "expected ApprovalRequired, got Applies({other:?})"
                )));
            }
        }
    }

    #[test]
    fn prop_fork_changes_line_and_refuses_update_while_preserving_lineage(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        name in prog_name_strategy(),
        v1 in 2u64..500,
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let parent = export_bundle(&key_a, &name, v1, b"parent".to_vec())?;
        let spec = ProgramSpec {
            name: &name,
            version: v1 + 1,
            licence: Some("MIT"),
            description: Some("forked"),
            categories: &["tool"],
            http_fetch_sources: &[],
            level: None,
        };
        let forked = fork(&parent, b"forked".to_vec(), spec, &key_b)
            .map_err(|err| TestCaseError::fail(format!("fork failed: {err}")))?;
        prop_assert_eq!(forked.manifest().parent(), Some(&parent.identity()));

        let installed = parent.provenance();
        let wrong_line = check_line(&installed, forked.manifest());
        prop_assert!(matches!(wrong_line, Err(UpdateRefusal::WrongLine { .. })), "expected Err");

        let older = export_bundle(&key_a, &name, v1 - 1, b"older".to_vec())?;
        let not_newer = check_line(&installed, older.manifest());
        prop_assert!(matches!(not_newer, Err(UpdateRefusal::NotNewer { .. })), "expected Err");
    }

    #[test]
    fn prop_registry_net_request_response_json_roundtrip(
        seed in any::<[u8; 32]>(),
        name in prog_name_strategy(),
        version in 1u64..500,
        listed in any::<bool>(),
        limit in 1usize..500,
        offset in 0u64..1000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let bundle = export_bundle(&key, &name, version, b"net-payload".to_vec())?;
        let record = bundle.record();
        let hash = bundle.identity().content_hash;

        let requests = [
            RegistryRequest::List {
                author: Some(bundle.identity().author),
                name: Some(name),
            },
            RegistryRequest::Fetch {
                content_hash: hash.clone(),
            },
            RegistryRequest::Publish {
                length: u64::try_from(bundle.to_bytes().len()).unwrap_or(0),
            },
            RegistryRequest::Unpublish {
                content_hash: hash,
                signature: "00".repeat(64),
            },
            RegistryRequest::Tombstones {
                offset: Some(offset),
                limit: Some(limit),
            },
        ];
        for req in &requests {
            let wire = serde_json::to_string(req)
                .map_err(|err| TestCaseError::fail(format!("serialize req: {err}")))?;
            let back: RegistryRequest = serde_json::from_str(&wire)
                .map_err(|err| TestCaseError::fail(format!("deserialize req: {err}")))?;
            prop_assert_eq!(&back, req);
        }

        let responses = [
            RegistryResponse::Records { count: 1 },
            RegistryResponse::Bundle { length: 128 },
            RegistryResponse::Published {
                record: record.clone(),
                listed,
            },
            RegistryResponse::Unpublished { record },
            RegistryResponse::Error {
                code: "not_found".to_owned(),
                message: "missing bundle".to_owned(),
            },
        ];
        for resp in &responses {
            let wire = serde_json::to_string(resp)
                .map_err(|err| TestCaseError::fail(format!("serialize resp: {err}")))?;
            let back: RegistryResponse = serde_json::from_str(&wire)
                .map_err(|err| TestCaseError::fail(format!("deserialize resp: {err}")))?;
            prop_assert_eq!(&back, resp);
        }

        prop_assert_eq!(REGISTRY_ALPN, b"/id-program-registry/1");
        prop_assert!(MAX_BUNDLE_FILE_BYTES > 0);
        prop_assert!(MAX_LIST_RECORDS > 0);
    }

    #[test]
    fn prop_discover_deduplicates_sorts_and_isolates_tampered_records(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        name in prog_name_strategy(),
        v1 in 2u64..200,
        d1 in 1u64..50,
        d2 in 1u64..50,
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);

        let b1 = export_bundle(&key_a, &name, v1, b"v1".to_vec())?;
        let b2 = export_bundle(&key_a, &name, v1 + d1, b"v2".to_vec())?;
        let b3 = export_bundle(&key_a, &name, v1 + d1 + d2, b"v3".to_vec())?;
        let other_line = export_bundle(&key_b, &name, v1 + d1 + d2 + 1, b"other".to_vec())?;

        let mut tampered = b2.record();
        tampered.bundle_signature = "00".repeat(64);

        let installed = b1.provenance();
        let offered = [
            b3.record(),
            b1.record(),
            b2.record(),
            b2.record(),
            other_line.record(),
            tampered,
        ];
        let found = discover(&installed, offered.iter());
        prop_assert_eq!(found.candidates, vec![b2.identity(), b3.identity()]);
        prop_assert_eq!(found.unverified.len(), 1);
        prop_assert_eq!(found.unverified[0].0, 5);
    }
}
