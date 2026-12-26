//! Integration property-based tests for pre-network validation contracts in
//! [`id_sync::replay`] (`src/replay/https.rs`).
//!
//! Every property exercises fail-closed validation (bare HTTPS origin,
//! inventory cursor rules, and object ID syntax) that rejects invalid inputs
//! before any network I/O is attempted.
//!
//! Audited slice: `pkgs/id/crates/id-sync/src/replay/https.rs` (Run 81, `#17`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::replay::{ReplayGraph, check_id, fetch_https, mirror_https_page};
use proptest::prelude::*;
use tempfile::tempdir;

const VALID_ORIGIN: &str = "https://mirror.example";
const VALID_ID: &str = "18ee18c005fdf486188adf97a43f31bdf55a9f60aeeab08d4cb351806a6f7a86";

fn invalid_origin_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        // Non-HTTPS scheme
        "[a-z0-9]{1,12}".prop_map(|h| format!("http://{h}.example")),
        "[a-z0-9]{1,12}".prop_map(|h| format!("ftp://{h}.example")),
        // Non-root path
        ("[a-z0-9]{1,10}", "[a-z0-9_-]{1,12}")
            .prop_map(|(h, p)| format!("https://{h}.example/{p}")),
        // Userinfo / credentials
        ("[a-z0-9]{1,8}", "[a-z0-9]{1,10}")
            .prop_map(|(u, h)| format!("https://{u}@{h}.example")),
        ("[a-z0-9]{1,8}", "[a-z0-9]{1,8}", "[a-z0-9]{1,10}")
            .prop_map(|(u, p, h)| format!("https://{u}:{p}@{h}.example")),
        // Query string
        ("[a-z0-9]{1,10}", "[a-z0-9]{1,8}")
            .prop_map(|(h, q)| format!("https://{h}.example/?k={q}")),
        // Fragment
        ("[a-z0-9]{1,10}", "[a-z0-9]{1,8}")
            .prop_map(|(h, f)| format!("https://{h}.example/#{f}")),
        // Malformed URL
        Just(String::new()),
        Just("not-a-url".to_owned()),
    ]
}

fn invalid_cursor_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        // Empty cursor
        Just(String::new()),
        // Exceeds 2048 UTF-16 code units (ASCII)
        (2049_usize..=2080).prop_map(|n| "a".repeat(n)),
        // Exceeds 2048 UTF-16 code units via supplementary-plane chars (2 units each)
        (1025_usize..=1040).prop_map(|n| "\u{1F600}".repeat(n)),
        // Contains ASCII control characters
        ("[a-zA-Z0-9]{0,8}", 0_u8..32_u8, "[a-zA-Z0-9]{0,8}")
            .prop_map(|(pre, ctl, post)| format!("{pre}{}{post}", char::from(ctl))),
        // Contains DEL (0x7F)
        ("[a-zA-Z0-9]{0,8}", "[a-zA-Z0-9]{0,8}")
            .prop_map(|(pre, post)| format!("{pre}\u{007f}{post}")),
    ]
}

fn invalid_id_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        // Empty or wrong-length lowercase hex
        "[0-9a-f]{0,63}",
        "[0-9a-f]{65,80}",
        // Uppercase hex characters in a 64-char string
        "[0-9A-F]{64}".prop_filter("must contain uppercase", |s| s.bytes().any(|b| b.is_ascii_uppercase())),
        // Path traversal / non-hex characters
        Just("../private".to_owned()),
        "[g-z]{1,64}",
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 32, ..ProptestConfig::default() })]

    /// Both `fetch_https` and `mirror_https_page` fail closed on any origin
    /// that is not a bare `https://<host>[:<port>]/` URL before touching the
    /// network.
    #[test]
    fn non_bare_https_origins_are_rejected_offline(
        origin in invalid_origin_strategy(),
        include_untrusted in any::<bool>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = tempdir().unwrap();
            let graph = ReplayGraph::open(dir.path(), &[]).unwrap();

            let fetch_res = fetch_https(&graph, &origin, VALID_ID, include_untrusted).await;
            assert!(fetch_res.is_err(), "fetch_https accepted invalid origin: {origin}");

            let mirror_res = mirror_https_page(&graph, &origin, None, include_untrusted).await;
            assert!(mirror_res.is_err(), "mirror_https_page accepted invalid origin: {origin}");
        });
    }

    /// `mirror_https_page` rejects empty, control-bearing, or >2048 UTF-16
    /// code-unit cursors before issuing any HTTP request.
    #[test]
    fn invalid_cursors_are_rejected_before_network_io(
        cursor in invalid_cursor_strategy(),
        include_untrusted in any::<bool>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = tempdir().unwrap();
            let graph = ReplayGraph::open(dir.path(), &[]).unwrap();

            let res =
                mirror_https_page(&graph, VALID_ORIGIN, Some(&cursor), include_untrusted).await;
            assert!(res.is_err(), "mirror_https_page accepted invalid cursor");
        });
    }

    /// `fetch_https` rejects every object ID rejected by `check_id` before
    /// attempting any HTTP fetch.
    #[test]
    fn invalid_object_ids_are_rejected_before_network_io(
        bad_id in invalid_id_strategy(),
        include_untrusted in any::<bool>(),
    ) {
        prop_assume!(check_id(&bad_id).is_err());

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = tempdir().unwrap();
            let graph = ReplayGraph::open(dir.path(), &[]).unwrap();

            let res = fetch_https(&graph, VALID_ORIGIN, &bad_id, include_untrusted).await;
            assert!(res.is_err(), "fetch_https accepted invalid id: {bad_id}");
        });
    }
}
