//! Property-based tests for `id_sync::replay::https` fail-closed origin and
//! inventory cursor validation in `fetch_https` and `mirror_https_page`
//! (all invalid inputs rejected deterministically before any network I/O).

use id_sync::replay::{ReplayGraph, fetch_https, mirror_https_page};
use proptest::prelude::*;
use tempfile::tempdir;

const SAMPLE_ID: &str = "18ee18c005fdf486188adf97a43f31bdf55a9f60aeeab08d4cb351806a6f7a86";

fn run_async<F, T>(fut: F) -> Result<T, String>
where
    F: std::future::Future<Output = T>,
{
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| format!("runtime build failed: {err}"))?;
    Ok(rt.block_on(fut))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn non_https_origins_are_rejected_before_network_io(
        scheme in prop_oneof![Just("http"), Just("ftp"), Just("ws"), Just("wss")],
        host in "[a-z]{3,12}\\.example",
        include_untrusted in any::<bool>(),
    ) {
        let origin = format!("{scheme}://{host}");
        let dir = match tempdir() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                unreachable!()
            }
        };
        let graph = match ReplayGraph::open(dir.path(), &[]) {
            Ok(g) => g,
            Err(err) => {
                prop_assert!(false, "ReplayGraph::open failed: {err}");
                unreachable!()
            }
        };

        let fetch_res = run_async(fetch_https(&graph, &origin, SAMPLE_ID, include_untrusted));
        prop_assert!(matches!(fetch_res, Ok(Err(_))));

        let mirror_res = run_async(mirror_https_page(&graph, &origin, None, include_untrusted));
        prop_assert!(matches!(mirror_res, Ok(Err(_))));
    }

    #[test]
    fn https_origins_with_path_query_fragment_or_credentials_are_rejected(
        host in "[a-z]{3,10}\\.example",
        suffix in prop_oneof![
            "[a-z]{1,8}".prop_map(|p| format!("/{p}")),
            "[a-z]{1,8}".prop_map(|q| format!("/?k={q}")),
            "[a-z]{1,8}".prop_map(|f| format!("/#{f}")),
        ],
        with_creds in any::<bool>(),
    ) {
        let origin = if with_creds {
            format!("https://user:pass@{host}{suffix}")
        } else {
            format!("https://{host}{suffix}")
        };
        let dir = match tempdir() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                unreachable!()
            }
        };
        let graph = match ReplayGraph::open(dir.path(), &[]) {
            Ok(g) => g,
            Err(err) => {
                prop_assert!(false, "ReplayGraph::open failed: {err}");
                unreachable!()
            }
        };

        let fetch_res = run_async(fetch_https(&graph, &origin, SAMPLE_ID, false));
        prop_assert!(matches!(fetch_res, Ok(Err(_))));

        let mirror_res = run_async(mirror_https_page(&graph, &origin, None, false));
        prop_assert!(matches!(mirror_res, Ok(Err(_))));
    }

    #[test]
    fn mirror_https_page_rejects_empty_control_or_overlong_cursors_before_network_io(
        kind in 0_u8..3_u8,
        prefix in "[a-zA-Z0-9_-]{0,12}",
        ctrl_byte in prop_oneof![0_u8..=31_u8, Just(127_u8)],
        extra_len in 1_usize..=64_usize,
    ) {
        let bad_cursor = match kind {
            0 => String::new(),
            1 => {
                let mut s = prefix;
                s.push(char::from(ctrl_byte));
                s
            }
            _ => "a".repeat(2048 + extra_len),
        };
        let dir = match tempdir() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                unreachable!()
            }
        };
        let graph = match ReplayGraph::open(dir.path(), &[]) {
            Ok(g) => g,
            Err(err) => {
                prop_assert!(false, "ReplayGraph::open failed: {err}");
                unreachable!()
            }
        };

        let mirror_res = run_async(mirror_https_page(
            &graph,
            "https://mirror.example",
            Some(bad_cursor.as_str()),
            false,
        ));
        prop_assert!(matches!(mirror_res, Ok(Err(_))));
    }

    #[test]
    fn fetch_https_rejects_malformed_object_ids_before_network_io(
        bad_id in prop_oneof![
            Just(String::new()),
            "[a-f0-9]{1,63}",
            "[a-f0-9]{65,80}",
            "[g-z]{64}",
        ],
    ) {
        let dir = match tempdir() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                unreachable!()
            }
        };
        let graph = match ReplayGraph::open(dir.path(), &[]) {
            Ok(g) => g,
            Err(err) => {
                prop_assert!(false, "ReplayGraph::open failed: {err}");
                unreachable!()
            }
        };

        let fetch_res = run_async(fetch_https(&graph, "https://mirror.example", &bad_id, false));
        prop_assert!(matches!(fetch_res, Ok(Err(_))));
    }
}
