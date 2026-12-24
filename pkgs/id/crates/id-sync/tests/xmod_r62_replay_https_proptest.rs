//! Run 62 property-based audit tests for `id_sync::replay::https`.
//!
//! Verifies fail-closed pre-network validation on `fetch_https` and
//! `mirror_https_page`: non-bare HTTPS origins (HTTP scheme, userinfo,
//! non-root path, query, fragment), malformed object IDs, and invalid
//! pagination cursors (empty, control characters, > 2048 UTF-16 code units)
//! are all rejected deterministically without making any network calls.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::replay::ReplayGraph;
use id_sync::replay::https::{fetch_https, mirror_https_page};
use proptest::prelude::*;
use tempfile::tempdir;

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("build current-thread runtime")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_fetch_https_rejects_non_bare_https_origins_before_network(
        label in "[a-z0-9]{1,12}",
        extra in "[a-z0-9]{1,8}",
        include_untrusted in any::<bool>(),
    ) {
        let runtime = rt();
        let dir = tempdir().unwrap();
        let graph = ReplayGraph::open(dir.path(), &[]).unwrap();
        let valid_id = "a".repeat(64);
        let bad_origins = [
            format!("http://{label}.example"),
            format!("https://user@{label}.example"),
            format!("https://{label}.example/{extra}"),
            format!("https://{label}.example/?q={extra}"),
            format!("https://{label}.example/#{extra}"),
        ];
        runtime.block_on(async {
            for origin in &bad_origins {
                let err = fetch_https(&graph, origin, &valid_id, include_untrusted)
                    .await
                    .expect_err("non-bare origin must fail before network");
                assert!(
                    err.to_string().contains("expected a bare HTTPS origin"),
                    "unexpected error for {origin}: {err}"
                );
            }
        });
    }

    #[test]
    fn prop_fetch_https_rejects_invalid_object_ids_before_network(
        bad_id in prop_oneof![
            Just(String::new()),
            Just("A".repeat(64)),
            Just("a".repeat(63)),
            Just("a".repeat(65)),
            Just("../etc/passwd".to_owned()),
            "[g-z]{1,32}",
        ],
        include_untrusted in any::<bool>(),
    ) {
        let runtime = rt();
        let dir = tempdir().unwrap();
        let graph = ReplayGraph::open(dir.path(), &[]).unwrap();
        runtime.block_on(async {
            let res = fetch_https(&graph, "https://mirror.example", &bad_id, include_untrusted).await;
            assert!(res.is_err(), "invalid object id {bad_id:?} must be rejected");
        });
    }

    #[test]
    fn prop_mirror_https_page_rejects_invalid_cursors_before_network(
        bad_cursor in prop_oneof![
            Just(String::new()),
            Just("a".repeat(2049)),
            Just("\u{1F600}".repeat(1025)),
            "[a-z]{0,8}\n[a-z]{0,8}",
            "[a-z]{0,8}\r[a-z]{0,8}",
            "[a-z]{0,8}\t[a-z]{0,8}",
        ],
        include_untrusted in any::<bool>(),
    ) {
        let runtime = rt();
        let dir = tempdir().unwrap();
        let graph = ReplayGraph::open(dir.path(), &[]).unwrap();
        runtime.block_on(async {
            let err = mirror_https_page(
                &graph,
                "https://mirror.example",
                Some(&bad_cursor),
                include_untrusted,
            )
            .await
            .expect_err("invalid cursor must fail before network");
            assert!(
                err.to_string().contains("invalid inventory cursor"),
                "unexpected error for cursor len {}: {err}",
                bad_cursor.len()
            );
        });
    }

    #[test]
    fn prop_mirror_https_page_rejects_non_bare_origins_before_network(
        label in "[a-z0-9]{1,12}",
        include_untrusted in any::<bool>(),
    ) {
        let runtime = rt();
        let dir = tempdir().unwrap();
        let graph = ReplayGraph::open(dir.path(), &[]).unwrap();
        let bad_origins = [
            format!("http://{label}.example"),
            format!("https://{label}.example/sub"),
            format!("https://u:p@{label}.example"),
        ];
        runtime.block_on(async {
            for origin in &bad_origins {
                let err = mirror_https_page(&graph, origin, None, include_untrusted)
                    .await
                    .expect_err("non-bare origin must fail");
                assert!(err.to_string().contains("expected a bare HTTPS origin"));
            }
        });
    }
}
