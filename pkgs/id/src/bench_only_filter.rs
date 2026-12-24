//! Benchmark-only `--only` selector validation for `world_bench` (#20444).
//!
//! `world_bench --only <name>` runs a single benchmark. An unknown name is
//! rejected with exit code 2 and the list of valid names, so a typo'd
//! `--only` in a benchmark run fails fast instead of silently running
//! nothing. That rejection lived inline in the bench's `main` since #4623
//! with only manual verification; it lives here — following the
//! `bench_ack_mode` precedent for bench-support code in this library — so
//! the normal `cargo test` path for pkgs/id pins it.
//!
//! Nothing outside the bench calls this module.

/// The benchmarks `world_bench` can run, in the order the bench's `main`
/// dispatches them. This is the single source of truth for the `--only`
/// selector: the bench iterates these names and validation checks
/// against them.
pub const BENCHMARKS: [&str; 23] = [
    "journal_append_fsync",
    "namespace_resolution",
    "graph_query_fanout",
    "blob_gc_partition",
    "checkpoint_compaction",
    "guest_replay",
    "journal_replay_long",
    "session_fanout",
    "hot_world_sustained",
    "capacity_profile",
    "capacity_transport_iroh",
    "session_roundtrip",
    "session_roundtrip_wan_host",
    "session_roundtrip_wan_client",
    "many_worlds",
    "fuel_spin_isolation",
    "fuel_spin_persistent",
    "stress_gen",
    "stress_selfcheck",
    "ticker_selfcheck",
    "stress_mem",
    "stress_join",
    "frame_cost",
];

/// Exit code the bench terminates with when `--only` names no known
/// benchmark.
pub const UNKNOWN_ONLY_EXIT_CODE: i32 = 2;

/// Whether `name` is a registered `world_bench` benchmark name.
pub fn is_known_benchmark(name: &str) -> bool {
    BENCHMARKS.contains(&name)
}

/// Zero-based dispatch index of `name` in [`BENCHMARKS`], or `None` if unknown.
pub fn benchmark_index(name: &str) -> Option<usize> {
    BENCHMARKS.iter().position(|&candidate| candidate == name)
}

/// Return all registered benchmark names starting with `prefix` in dispatch order.
pub fn matching_benchmarks(prefix: &str) -> Vec<&'static str> {
    BENCHMARKS
        .iter()
        .copied()
        .filter(|name| name.starts_with(prefix))
        .collect()
}

/// The rejection message for an `--only` value, or `None` when the value
/// is acceptable (a known benchmark name, or no `--only` at all).
///
/// The message is exactly what the bench prints to stderr before exiting
/// with [`UNKNOWN_ONLY_EXIT_CODE`]: the offending name, then the valid
/// benchmark names.
pub fn only_rejection(only: Option<&str>) -> Option<String> {
    let name = only?;
    if is_known_benchmark(name) {
        return None;
    }
    Some(format!(
        "error: unknown benchmark '{name}' in --only\nvalid benchmark names: {}",
        BENCHMARKS.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use std::collections::HashSet;

    use super::{
        BENCHMARKS, UNKNOWN_ONLY_EXIT_CODE, benchmark_index, is_known_benchmark,
        matching_benchmarks, only_rejection,
    };

    #[test]
    fn unknown_name_is_rejected_with_valid_names_listed() {
        let message = only_rejection(Some("does-not-exist"))
            .expect("an unknown --only name must be rejected");
        assert!(
            message.contains("error: unknown benchmark 'does-not-exist' in --only"),
            "rejection must name the offending value: {message}"
        );
        for name in BENCHMARKS {
            assert!(
                message.contains(name),
                "rejection must list valid benchmark name {name}: {message}"
            );
        }
        assert_eq!(UNKNOWN_ONLY_EXIT_CODE, 2);
    }

    #[test]
    fn known_name_is_accepted() {
        assert_eq!(only_rejection(Some("guest_replay")), None);
    }

    #[test]
    fn every_listed_benchmark_is_accepted() {
        for name in BENCHMARKS {
            assert_eq!(
                only_rejection(Some(name)),
                None,
                "listed benchmark {name} must be accepted by --only validation"
            );
        }
    }

    #[test]
    fn absent_only_is_accepted() {
        assert_eq!(only_rejection(None), None);
    }

    #[test]
    fn lookup_and_prefix_helpers_match_dispatch_order() {
        assert!(is_known_benchmark("journal_append_fsync"));
        assert!(!is_known_benchmark("unknown_bench"));
        assert_eq!(benchmark_index("journal_append_fsync"), Some(0));
        assert_eq!(benchmark_index("frame_cost"), Some(BENCHMARKS.len() - 1));
        assert_eq!(benchmark_index("unknown_bench"), None);

        assert_eq!(
            matching_benchmarks("stress_"),
            vec![
                "stress_gen",
                "stress_selfcheck",
                "stress_mem",
                "stress_join"
            ]
        );
        assert!(matching_benchmarks("no_such_prefix_").is_empty());
    }

    #[test]
    fn benchmark_registry_has_unique_trimmed_names() {
        let mut seen = HashSet::new();
        for name in BENCHMARKS {
            assert_eq!(
                name,
                name.trim(),
                "benchmark name must not have padding: {name}"
            );
            assert!(!name.is_empty(), "benchmark name must not be empty");
            assert!(seen.insert(name), "duplicate benchmark name: {name}");
        }
    }
}
