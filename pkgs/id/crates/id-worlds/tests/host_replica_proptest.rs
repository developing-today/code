//! Property-based tests for `id_worlds::host_replica`.

use id_worlds::host_replica::{
    HostReplicaRegistry, HostedReplicaStatus, REPLICA_DIR_NAME, REPLICA_REGISTRY_FILE,
    REPLICA_REGISTRY_VERSION, RemovedReplica, ReplicaError, ReplicaPlacement,
    parse_source_key_hex, validate_replica_name,
};
use id_worlds::world::{PromotionPolicy, ReplicaCursor, ReplicaStatus, WriterHead};
use proptest::prelude::*;
use tempfile::TempDir;

fn encode_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn encode_hex_upper(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02X}");
    }
    out
}

fn arb_valid_replica_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}".prop_filter("must not equal reserved registry filename", |s| {
        s != REPLICA_REGISTRY_FILE
    })
}

fn arb_cursor() -> impl Strategy<Value = ReplicaCursor> {
    (1u64..=1_000_000, 0u64..=1_000_000, 1u32..=16).prop_map(|(entries, sequence, header_version)| {
        ReplicaCursor {
            entries,
            sequence,
            header_version,
        }
    })
}

proptest! {
    #[test]
    fn parse_source_key_hex_roundtrips_lower_and_upper(raw in any::<[u8; 32]>()) {
        let lower = encode_hex_lower(&raw);
        let upper = encode_hex_upper(&raw);
        let parsed_lower = parse_source_key_hex(&lower)
            .map_err(|e| TestCaseError::fail(format!("lowercase hex failed: {e}")))?;
        let parsed_upper = parse_source_key_hex(&upper)
            .map_err(|e| TestCaseError::fail(format!("uppercase hex failed: {e}")))?;
        prop_assert_eq!(parsed_lower, raw);
        prop_assert_eq!(parsed_upper, raw);
    }

    #[test]
    fn parse_source_key_hex_rejects_wrong_length_or_non_hex(
        s in "[^0-9a-fA-F]{1,8}|[0-9a-f]{0,63}|[0-9a-f]{65,96}"
    ) {
        let res = parse_source_key_hex(&s);
        prop_assert!(matches!(res, Err(ReplicaError::InvalidSourceKey(_))));
    }

    #[test]
    fn validate_replica_name_accepts_safe_names_and_rejects_reserved_or_dot(
        valid in arb_valid_replica_name(),
        suffix in "[a-z0-9_-]{0,12}",
    ) {
        prop_assert!(validate_replica_name(&valid).is_ok());

        let leading_dot = format!(".{suffix}");
        prop_assert!(matches!(
            validate_replica_name(&leading_dot),
            Err(ReplicaError::InvalidName(_))
        ));

        let with_nul = format!("{valid}\0{suffix}");
        prop_assert!(matches!(
            validate_replica_name(&with_nul),
            Err(ReplicaError::InvalidName(_))
        ));

        prop_assert!(matches!(
            validate_replica_name(REPLICA_REGISTRY_FILE),
            Err(ReplicaError::InvalidName(_))
        ));
    }

    #[test]
    fn placement_status_and_lag_invariants(
        name in arb_valid_replica_name(),
        world_id in arb_valid_replica_name(),
        generation in 1u64..=10_000,
        cursor in arb_cursor(),
        key_bytes in any::<[u8; 32]>(),
        digest_bytes in any::<[u8; 32]>(),
        extra_entries in 0u64..=10_000,
    ) {
        let key_hex = encode_hex_lower(&key_bytes);
        let digest_hex = encode_hex_lower(&digest_bytes);
        let mut inner = ReplicaStatus::new(world_id.clone(), cursor);
        inner.source_key_hex = Some(key_hex.clone());
        inner.journal_digest = Some(digest_hex.clone());

        let placement = ReplicaPlacement {
            name: name.clone(),
            generation,
            status: inner,
        };

        prop_assert_eq!(placement.world_id(), world_id.as_str());
        prop_assert_eq!(placement.cursor(), cursor);
        prop_assert_eq!(placement.source_key_hex(), key_hex.as_str());
        prop_assert_eq!(placement.journal_digest(), digest_hex.as_str());
        let decoded_key = placement
            .source_key_bytes()
            .map_err(|e| TestCaseError::fail(format!("source_key_bytes failed: {e}")))?;
        prop_assert_eq!(decoded_key, key_bytes);

        let placement_json = serde_json::to_string(&placement)
            .map_err(|e| TestCaseError::fail(format!("serialize placement failed: {e}")))?;
        let placement_back: ReplicaPlacement = serde_json::from_str(&placement_json)
            .map_err(|e| TestCaseError::fail(format!("deserialize placement failed: {e}")))?;
        prop_assert_eq!(placement_back, placement.clone());

        let writer_head = WriterHead::new(
            cursor.entries.saturating_add(extra_entries),
            Some(cursor.sequence.saturating_add(extra_entries)),
        );
        let status = HostedReplicaStatus::from_placement(&placement).with_writer_head(&writer_head);
        prop_assert_eq!(status.world_id(), world_id.as_str());
        prop_assert_eq!(status.cursor(), cursor);
        prop_assert!(status.status.is_replica);
        prop_assert_eq!(status.status.promotion_policy, PromotionPolicy::NeverPromote);
        let lag = status
            .lag
            .as_ref()
            .ok_or_else(|| TestCaseError::fail("expected lag to be populated"))?;
        prop_assert_eq!(lag.lag_entries, extra_entries);

        let removed = RemovedReplica {
            name,
            world_id,
            cursor,
            removed: true,
        };
        let removed_json = serde_json::to_string(&removed)
            .map_err(|e| TestCaseError::fail(format!("serialize RemovedReplica failed: {e}")))?;
        let removed_back: RemovedReplica = serde_json::from_str(&removed_json)
            .map_err(|e| TestCaseError::fail(format!("deserialize RemovedReplica failed: {e}")))?;
        prop_assert_eq!(removed_back, removed);
    }

    #[test]
    fn empty_registry_forbids_promotion_and_fails_closed_on_unknown(
        name in arb_valid_replica_name(),
    ) {
        prop_assert_eq!(REPLICA_DIR_NAME, ".replicas");
        prop_assert_eq!(REPLICA_REGISTRY_VERSION, 1);

        let dir = TempDir::new()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let registry = HostReplicaRegistry::open(dir.path())
            .map_err(|e| TestCaseError::fail(format!("open failed: {e}")))?;
        prop_assert_eq!(registry.root(), dir.path());

        let listed = registry
            .list()
            .map_err(|e| TestCaseError::fail(format!("list failed: {e}")))?;
        prop_assert!(listed.is_empty());

        prop_assert!(
            matches!(registry.get(&name), Err(ReplicaError::NotFound { .. })),
            "expected NotFound from get"
        );
        prop_assert!(
            matches!(registry.status(&name), Err(ReplicaError::NotFound { .. })),
            "expected NotFound from status"
        );
        prop_assert!(
            matches!(
                registry.promote(&name),
                Err(ReplicaError::PromotionForbidden { .. })
            ),
            "expected PromotionForbidden from promote"
        );
    }
}
