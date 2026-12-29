//! Property-based audit tests for `id_store::collab_graph::close::access`
//! (`AccessOp`, `AccessChange`, `DocumentLog::{access_history, record_access}`).

use ed25519_dalek::SigningKey;
use id_store::collab_graph::{AccessChange, AccessOp, Descriptor, DocumentLog};
use proptest::prelude::*;
use serde_json::{Value, json};
use tempfile::tempdir;

const MAX_SAFE_INDEX: u64 = (1_u64 << 53) - 1;

fn proptest_cfg(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

fn hex64(seed: [u8; 32]) -> String {
    hex::encode(seed)
}

fn graph_id(seed: [u8; 32]) -> String {
    format!("content/raw-blake3-256.{}", hex::encode(seed))
}

fn make_descriptor(
    origin_bytes: [u8; 32],
    owner_bytes: [u8; 32],
    build_bytes: [u8; 32],
    owner_kind: &str,
    mode_idx: u8,
    classification: &str,
) -> Result<Descriptor, String> {
    let mode = match mode_idx % 4 {
        0 => "rich",
        1 => "markdown",
        2 => "plain",
        _ => "raw",
    };
    Descriptor::new(
        &hex64(origin_bytes),
        owner_kind,
        &graph_id(owner_bytes),
        mode,
        &graph_id(build_bytes),
        classification,
    )
    .map_err(|err| format!("descriptor failed: {err}"))
}

fn sample_pm(text: &str) -> Value {
    json!({
        "type": "doc",
        "content": [
            {
                "type": "paragraph",
                "content": [
                    { "type": "text", "text": text }
                ]
            }
        ]
    })
}

proptest! {
    #![proptest_config(proptest_cfg(24))]

    #[test]
    fn prop_access_history_rejects_namespace_owned_descriptors(
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        mode_idx in any::<u8>(),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("access_ns.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let desc = make_descriptor(origin_bytes, owner_bytes, build_bytes, "namespace", mode_idx, "public")
            .map_err(TestCaseError::fail)?;
        log.create(&desc, &sample_pm("namespace-doc"))
            .map_err(|err| TestCaseError::fail(format!("create: {err}")))?;

        prop_assert!(log.access_history(&desc, "sensitive").is_err());
    }

    #[test]
    fn prop_access_history_rejects_unregistered_group_descriptors(
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        mode_idx in any::<u8>(),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("access_unreg.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let desc = make_descriptor(origin_bytes, owner_bytes, build_bytes, "group", mode_idx, "internal")
            .map_err(TestCaseError::fail)?;

        prop_assert!(log.access_history(&desc, "sensitive").is_err());
    }

    #[test]
    fn prop_record_access_rejects_namespace_ceiling_or_max_index_overflow(
        key_bytes in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        raw_bytes in proptest::collection::vec(any::<u8>(), 1..=64),
        extra_ms in 1_u64..100_000,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("access_guard.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let signer = SigningKey::from_bytes(&key_bytes);

        let ns_desc = make_descriptor(origin_bytes, owner_bytes, build_bytes, "namespace", 0, "public")
            .map_err(TestCaseError::fail)?;
        let ns_res = log.record_access(
            &ns_desc,
            AccessOp::Membership(raw_bytes.clone()),
            AccessChange {
                signer: &signer,
                at_ms: 1_700_000_000_000,
                ceiling: "sensitive",
                expected_head: None,
            },
            |_| Ok(()),
        );
        prop_assert!(ns_res.is_err());

        let grp_desc = make_descriptor(origin_bytes, owner_bytes, build_bytes, "group", 1, "internal")
            .map_err(TestCaseError::fail)?;
        let ceiling_res = log.record_access(
            &grp_desc,
            AccessOp::Membership(raw_bytes.clone()),
            AccessChange {
                signer: &signer,
                at_ms: 1_700_000_000_000,
                ceiling: "public",
                expected_head: None,
            },
            |_| Ok(()),
        );
        prop_assert!(ceiling_res.is_err());

        let overflow_res = log.record_access(
            &grp_desc,
            AccessOp::Membership(raw_bytes),
            AccessChange {
                signer: &signer,
                at_ms: MAX_SAFE_INDEX.saturating_add(extra_ms),
                ceiling: "sensitive",
                expected_head: None,
            },
            |_| Ok(()),
        );
        prop_assert!(overflow_res.is_err());
    }

    #[test]
    fn prop_record_access_arbitrary_membership_bytes_fails_closed(
        key_bytes in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        raw_bytes in proptest::collection::vec(any::<u8>(), 0..=192),
        at_ms in 0_u64..10_000_000_000,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("access_fuzz.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let signer = SigningKey::from_bytes(&key_bytes);
        let grp_desc = make_descriptor(origin_bytes, owner_bytes, build_bytes, "group", 2, "public")
            .map_err(TestCaseError::fail)?;

        let res = log.record_access(
            &grp_desc,
            AccessOp::Membership(raw_bytes),
            AccessChange {
                signer: &signer,
                at_ms,
                ceiling: "sensitive",
                expected_head: None,
            },
            |_| Ok(()),
        );
        prop_assert!(res.is_err());
    }

    #[test]
    fn prop_access_op_membership_clone_and_equality(
        a in proptest::collection::vec(any::<u8>(), 0..=64),
        b in proptest::collection::vec(any::<u8>(), 0..=64),
    ) {
        let op_a = AccessOp::Membership(a.clone());
        let op_a_clone = op_a.clone();
        let op_b = AccessOp::Membership(b.clone());

        prop_assert!(op_a == op_a_clone);
        prop_assert_eq!(op_a == op_b, a == b);
    }
}
