//! Property-based tests for `id_sync::replay::https` input validation and
//! fail-closed boundaries before network I/O.

use std::future::Future;

use id_sync::replay::{ReplayGraph, fetch_https, mirror_https_page};
use proptest::prelude::*;
use tempfile::tempdir;

const VALID_OBJECT_ID: &str = "18ee18c005fdf486188adf97a43f31bdf55a9f60aeeab08d4cb351806a6f7a86";

fn run_async<F, T>(fut: F) -> Result<T, String>
where
    F: Future<Output = T>,
{
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| format!("failed to construct tokio runtime: {err}"))?;
    Ok(rt.block_on(fut))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn fetch_https_rejects_non_https_origins_before_network_io(
        scheme in prop_oneof![
            Just("http"),
            Just("ftp"),
            Just("ws"),
            Just("wss"),
            Just("file"),
            Just("data"),
        ],
        host in r"[a-z0-9]{1,12}\.[a-z]{2,6}",
        include_untrusted in any::<bool>(),
    ) {
        let origin = format!("{scheme}://{host}");
        let dir = tempdir();
        prop_assert!(dir.is_ok(), "tempdir creation failed");
        if let Ok(dir) = dir {
            let graph = ReplayGraph::open(dir.path(), &[]);
            prop_assert!(graph.is_ok(), "replay graph open failed");
            if let Ok(graph) = graph {
                let res = run_async(fetch_https(&graph, &origin, VALID_OBJECT_ID, include_untrusted));
                prop_assert!(matches!(res, Ok(Err(_))), "expected fail-closed error for origin {origin}");
            }
        }
    }

    #[test]
    fn fetch_https_rejects_origin_with_path_query_fragment_or_userinfo(
        host in r"[a-z0-9]{1,10}\.[a-z]{2,5}",
        suffix in prop_oneof![
            Just("/extra".to_owned()),
            Just("/try/replay-objects/v1/".to_owned()),
            Just("?foo=bar".to_owned()),
            Just("#frag".to_owned()),
        ],
        use_userinfo in any::<bool>(),
        include_untrusted in any::<bool>(),
    ) {
        let origin = if use_userinfo {
            format!("https://user:pass@{host}")
        } else {
            format!("https://{host}{suffix}")
        };
        let dir = tempdir();
        prop_assert!(dir.is_ok(), "tempdir creation failed");
        if let Ok(dir) = dir {
            let graph = ReplayGraph::open(dir.path(), &[]);
            prop_assert!(graph.is_ok(), "replay graph open failed");
            if let Ok(graph) = graph {
                let res = run_async(fetch_https(&graph, &origin, VALID_OBJECT_ID, include_untrusted));
                prop_assert!(matches!(res, Ok(Err(_))), "expected fail-closed error for origin {origin}");
            }
        }
    }

    #[test]
    fn fetch_https_rejects_malformed_object_ids_before_network_io(
        bad_id in prop_oneof![
            Just(String::new()),
            "[0-9a-f]{1,63}",
            "[0-9a-f]{65,80}",
            "[0-9A-F]{64}",
            "[g-z]{64}",
        ],
        include_untrusted in any::<bool>(),
    ) {
        let is_valid_hex_64 = bad_id.len() == 64
            && bad_id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        prop_assume!(!is_valid_hex_64);

        let dir = tempdir();
        prop_assert!(dir.is_ok(), "tempdir creation failed");
        if let Ok(dir) = dir {
            let graph = ReplayGraph::open(dir.path(), &[]);
            prop_assert!(graph.is_ok(), "replay graph open failed");
            if let Ok(graph) = graph {
                let res = run_async(fetch_https(&graph, "https://example.invalid", &bad_id, include_untrusted));
                prop_assert!(matches!(res, Ok(Err(_))), "expected fail-closed error for id {bad_id}");
            }
        }
    }

    #[test]
    fn mirror_https_page_rejects_invalid_cursors_before_network_io(
        bad_cursor in prop_oneof![
            Just(String::new()),
            Just("abc\ndef".to_owned()),
            Just("abc\rdef".to_owned()),
            Just("abc\tdef".to_owned()),
            Just("abc\x7fdef".to_owned()),
            Just("a".repeat(2049)),
        ],
        include_untrusted in any::<bool>(),
    ) {
        let dir = tempdir();
        prop_assert!(dir.is_ok(), "tempdir creation failed");
        if let Ok(dir) = dir {
            let graph = ReplayGraph::open(dir.path(), &[]);
            prop_assert!(graph.is_ok(), "replay graph open failed");
            if let Ok(graph) = graph {
                let res = run_async(mirror_https_page(
                    &graph,
                    "https://example.invalid",
                    Some(bad_cursor.as_str()),
                    include_untrusted,
                ));
                prop_assert!(matches!(res, Ok(Err(_))), "expected fail-closed error for invalid cursor");
            }
        }
    }
}
