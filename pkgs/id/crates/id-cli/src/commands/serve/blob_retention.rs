//! LRU planning for untagged fetched blobs retained by `id serve`.
//!
//! Iroh tags remain store roots. The cache planner only considers blobs that
//! have no tag; world-referenced blobs are conservatively protected because
//! the runtime holder table is not yet wired into this server path.

use iroh_blobs::Hash;

/// One untagged blob considered for the fetched-blob cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Candidate {
    /// Content hash.
    pub hash: Hash,
    /// Stored bytes. `None` means the backend could not report a safe size.
    pub bytes: Option<u64>,
    /// Monotonic access time; an unknown timestamp sorts before observed use.
    pub last_used_ms: u64,
    /// True when the current blob-gate reference index names this blob.
    pub world_referenced: bool,
}

/// The result of one deterministic cache-capacity decision.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct EvictionPlan {
    /// Unreferenced candidates that may be removed, in LRU order.
    pub evict: Vec<Hash>,
    /// Referenced or unsized candidates retained conservatively.
    pub retained: Vec<Hash>,
    /// Bytes by which protected content alone exceeds the configured cap.
    pub over_capacity_bytes: u64,
}

/// Select least-recently-used untagged blobs until the remaining byte count
/// is within `max_bytes`. World-referenced and unsized candidates are never
/// evicted. Ties are ordered by hash so the plan is deterministic.
pub(super) fn plan_eviction(_candidates: &[Candidate], _max_bytes: u64) -> EvictionPlan {
    // Replaced in the first green step; the baseline intentionally fails the
    // public-behavior tests below.
    EvictionPlan::default()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn hash(n: u8) -> Hash {
        Hash::from([n; 32])
    }

    #[test]
    fn test_lru_evicts_oldest_unreferenced_until_within_capacity() {
        let oldest = hash(1);
        let newest = hash(2);
        let plan = plan_eviction(
            &[
                Candidate {
                    hash: newest,
                    bytes: Some(6),
                    last_used_ms: 20,
                    world_referenced: false,
                },
                Candidate {
                    hash: oldest,
                    bytes: Some(6),
                    last_used_ms: 10,
                    world_referenced: false,
                },
            ],
            10,
        );

        assert_eq!(plan.evict, [oldest]);
        assert!(plan.retained.is_empty());
        assert_eq!(plan.over_capacity_bytes, 0);
    }

    #[test]
    fn test_world_referenced_copy_is_retained_and_over_capacity_is_reported() {
        let cache = hash(3);
        let only_world_copy = hash(4);
        let plan = plan_eviction(
            &[
                Candidate {
                    hash: cache,
                    bytes: Some(6),
                    last_used_ms: 5,
                    world_referenced: false,
                },
                Candidate {
                    hash: only_world_copy,
                    bytes: Some(8),
                    last_used_ms: 1,
                    world_referenced: true,
                },
            ],
            4,
        );

        assert_eq!(plan.evict, [cache]);
        assert_eq!(plan.retained, [only_world_copy]);
        assert_eq!(plan.over_capacity_bytes, 4);
    }

    #[test]
    fn test_unknown_size_is_retained_instead_of_undercounting_cache_pressure() {
        let unknown = hash(5);
        let plan = plan_eviction(
            &[Candidate {
                hash: unknown,
                bytes: None,
                last_used_ms: 0,
                world_referenced: false,
            }],
            0,
        );

        assert!(plan.evict.is_empty());
        assert_eq!(plan.retained, [unknown]);
        assert_eq!(plan.over_capacity_bytes, 0);
    }
}
