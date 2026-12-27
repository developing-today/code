//! Property-based invariant tests for `host_replica` and `session_host`.
//!
//! Guards durable replica placement and status serde round-trips, Ed25519 source
//! key hex decoding, lag attachment via `WriterHead`, structural never-promote
//! enforcement (`ReplicaError::PromotionForbidden`), and writer-coordinate validation.

use id_worlds::host_replica::{
    HostReplicaRegistry, HostedReplicaStatus, REPLICA_DIR_NAME, REPLICA_REGISTRY_FILE,
    REPLICA_REGISTRY_VERSION, RemovedReplica, ReplicaError, ReplicaPlacement,
};
use id_worlds::world::{PromotionPolicy, ReplicaCursor, ReplicaStatus, WriterHead};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn world_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,24}".prop_map(String::from)
}

fn hex_digest_64() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}".prop_map(String::from)
}

fn cursor_strategy() -> impl Strategy<Value = ReplicaCursor> {
    (1u64..100_000u64, 0u64..100_000u64, 1u32..16u32).prop_map(|(entries, sequence, header_version)| {
        ReplicaCursor {
            entries,
            sequence,
            header_version,
        }
    })
}

proptest! {
    #[test]
    fn replica_placement_and_hosted_status_serde_roundtrip(
        name in world_ident(),
        world_id in world_ident(),
        generation in 1u64..10_000u64,
        cursor in cursor_strategy(),
        key_bytes in any::<[u8; 32]>(),
        verified_at in prop::option::of(any::<u64>()),
        digest in hex_digest_64(),
    ) {
        prop_assert_eq!(REPLICA_DIR_NAME, ".replicas");
        prop_assert_eq!(REPLICA_REGISTRY_FILE, "registry.json");
        prop_assert_eq!(REPLICA_REGISTRY_VERSION, 1);

        let source_hex = encode_hex(&key_bytes);
        let placement = ReplicaPlacement {
            name: name.clone(),
            generation,
            status: ReplicaStatus {
                world_id: world_id.clone(),
                cursor,
                is_replica: true,
                promotion_policy: PromotionPolicy::NeverPromote,
                source_key_hex: Some(source_hex.clone()),
                verified_at_unix_secs: verified_at,
                journal_digest: Some(digest.clone()),
            },
        };

        prop_assert_eq!(placement.world_id(), world_id.as_str());
        prop_assert_eq!(placement.cursor(), cursor);
        prop_assert_eq!(placement.source_key_hex(), source_hex.as_str());
        prop_assert_eq!(placement.journal_digest(), digest.as_str());
        let decoded = placement
            .source_key_bytes()
            .map_err(|err| TestCaseError::fail(format!("decode valid source_key_bytes: {err}")))?;
        prop_assert_eq!(decoded, key_bytes);

        let encoded = serde_json::to_string(&placement)
            .map_err(|err| TestCaseError::fail(format!("serialize ReplicaPlacement: {err}")))?;
        let back: ReplicaPlacement = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize ReplicaPlacement: {err}")))?;
        prop_assert_eq!(back, placement.clone());

        let hosted = HostedReplicaStatus::from_placement(&placement);
        prop_assert_eq!(hosted.name.as_str(), name.as_str());
        prop_assert_eq!(hosted.generation, generation);
        prop_assert_eq!(hosted.world_id(), world_id.as_str());
        prop_assert_eq!(hosted.cursor(), cursor);
        prop_assert!(hosted.lag.is_none());

        let hosted_json = serde_json::to_string(&hosted)
            .map_err(|err| TestCaseError::fail(format!("serialize HostedReplicaStatus: {err}")))?;
        let hosted_back: HostedReplicaStatus = serde_json::from_str(&hosted_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize HostedReplicaStatus: {err}")))?;
        prop_assert_eq!(hosted_back, hosted);
    }

    #[test]
    fn replica_placement_rejects_malformed_source_key_hex(
        name in world_ident(),
        world_id in world_ident(),
        cursor in cursor_strategy(),
        bad_hex in "[g-z]{1,16}",
    ) {
        let missing = ReplicaPlacement {
            name: name.clone(),
            generation: 1,
            status: ReplicaStatus {
                world_id: world_id.clone(),
                cursor,
                is_replica: true,
                promotion_policy: PromotionPolicy::NeverPromote,
                source_key_hex: None,
                verified_at_unix_secs: None,
                journal_digest: None,
            },
        };
        prop_assert!(matches!(missing.source_key_bytes(), Err(ReplicaError::CorruptRegistry(_))));

        let invalid = ReplicaPlacement {
            name,
            generation: 1,
            status: ReplicaStatus {
                world_id,
                cursor,
                is_replica: true,
                promotion_policy: PromotionPolicy::NeverPromote,
                source_key_hex: Some(bad_hex),
                verified_at_unix_secs: None,
                journal_digest: None,
            },
        };
        prop_assert!(matches!(invalid.source_key_bytes(), Err(ReplicaError::CorruptRegistry(_))));
    }

    #[test]
    fn hosted_replica_status_with_writer_head_attaches_lag_and_roundtrips(
        name in world_ident(),
        world_id in world_ident(),
        generation in 1u64..1000u64,
        cursor in cursor_strategy(),
        delta_entries in 0u64..500u64,
        delta_seq in 0u64..500u64,
    ) {
        let placement = ReplicaPlacement {
            name,
            generation,
            status: ReplicaStatus {
                world_id,
                cursor,
                is_replica: true,
                promotion_policy: PromotionPolicy::NeverPromote,
                source_key_hex: None,
                verified_at_unix_secs: None,
                journal_digest: None,
            },
        };
        let writer_head = WriterHead::new(
            cursor.entries.saturating_add(delta_entries),
            Some(cursor.sequence.saturating_add(delta_seq)),
        );
        let status = HostedReplicaStatus::from_placement(&placement).with_writer_head(writer_head);
        prop_assert!(status.lag.is_some());

        let json = serde_json::to_string(&status)
            .map_err(|err| TestCaseError::fail(format!("serialize status with lag: {err}")))?;
        let back: HostedReplicaStatus = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize status with lag: {err}")))?;
        prop_assert_eq!(back, status);
    }

    #[test]
    fn removed_replica_serde_roundtrip(
        name in world_ident(),
        world_id in world_ident(),
        cursor in cursor_strategy(),
        removed in any::<bool>(),
    ) {
        let rec = RemovedReplica {
            name,
            world_id,
            cursor,
            removed,
        };
        let json = serde_json::to_string(&rec)
            .map_err(|err| TestCaseError::fail(format!("serialize RemovedReplica: {err}")))?;
        let back: RemovedReplica = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize RemovedReplica: {err}")))?;
        prop_assert_eq!(back, rec);
    }

    #[test]
    fn host_replica_registry_promote_forbidden_and_coords_validated(
        name in world_ident(),
        seq in any::<u64>(),
    ) {
        let temp = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("create tempdir: {err}")))?;
        let registry = HostReplicaRegistry::open(temp.path())
            .map_err(|err| TestCaseError::fail(format!("open empty registry: {err}")))?;

        let listed = registry
            .list()
            .map_err(|err| TestCaseError::fail(format!("list empty registry: {err}")))?;
        prop_assert!(listed.is_empty());

        prop_assert!(matches!(
            registry.promote(&name),
            Err(ReplicaError::PromotionForbidden { .. })
        ), "assertion failed");
        prop_assert!(matches!(
            registry.status_with_writer_coords(&name, None, Some(seq)),
            Err(ReplicaError::InvalidName(_))
        ));
    }
}
