//! Property-based tests for `http_fetch`, `http_request`, `ws_client`, and
//! `provider_broker` public world journal & actor contracts.
//!
//! Covers `JournalEntry::HttpFetchSources` and `JournalEntry::HttpFetchCapture`
//! version requirements and JSON round-trips, plus `WorldHandle` declared
//! `http.fetch` source-set idempotency, clearing, and ceiling enforcement.
//!
//! ABI scope: host-side native Rust property test exercising `http_fetch`,
//! `http_request`, `ws_client`, and `provider_broker` journal/actor contracts
//! in-process. Does not export or invoke Wasm32 guest `plaza_*`
//! (`../../../examples/roc-world/ABI.md`), browser Wasm32 `web_*`
//! (`../../../examples/roc-web-wasm/ABI.md`), or native `x64musl` stdio
//! (`../../../examples/roc-stdio/platform.roc`) FFI symbols directly.

use id_worlds::world::{
    JOURNAL_VERSION_HTTP_FETCH_CAPTURE, JOURNAL_VERSION_HTTP_FETCH_SOURCES, JournalEntry,
    MAX_JOURNAL_VERSION, WorldCore, WorldHandle, WorldLimits, journal_version_required_by,
};
use id_worlds::world_caps::{HttpFetchSource, MAX_HTTP_FETCH_SOURCES};
use proptest::prelude::*;

fn valid_host_entry_strategy() -> impl Strategy<Value = String> {
    (
        "[a-z]{1,10}",
        "[a-z]{2,6}",
        prop::option::of(1u16..=65535u16),
    )
        .prop_map(|(label, tld, port)| match port {
            Some(p) => format!("{label}.{tld}:{p}"),
            None => format!("{label}.{tld}"),
        })
}

fn http_fetch_source_strategy() -> impl Strategy<Value = HttpFetchSource> {
    (
        valid_host_entry_strategy(),
        prop::option::of(1u64..=86_400_000u64),
    )
        .prop_map(|(entry, capture_lifetime_ms)| HttpFetchSource {
            entry,
            capture_lifetime_ms,
        })
}

proptest! {
    #[test]
    fn prop_http_fetch_sources_journal_roundtrip_and_version(
        sources in prop::option::of(proptest::collection::vec(http_fetch_source_strategy(), 0..=8)),
    ) {
        let entry = JournalEntry::HttpFetchSources {
            sources: sources.clone(),
        };
        let req_ver = journal_version_required_by(&entry);
        prop_assert_eq!(req_ver, JOURNAL_VERSION_HTTP_FETCH_SOURCES);
        prop_assert!(req_ver <= MAX_JOURNAL_VERSION);

        let encoded = serde_json::to_value(&entry);
        prop_assert!(encoded.is_ok());
        if let Ok(val) = encoded {
            prop_assert_eq!(val["entry"].as_str(), Some("http_fetch_sources"));
            let decoded: Result<JournalEntry, _> = serde_json::from_value(val);
            prop_assert!(decoded.is_ok());
            if let Ok(back) = decoded {
                prop_assert_eq!(back, entry);
            }
        }
    }

    #[test]
    fn prop_http_fetch_capture_journal_roundtrip_and_version(
        host in valid_host_entry_strategy(),
        path in "[a-z0-9/_-]{0,24}",
        captured_at_ms in any::<u64>(),
        capture_lifetime_ms in prop::option::of(any::<u64>()),
    ) {
        let url = format!("https://{host}/{path}");
        let entry = JournalEntry::HttpFetchCapture {
            url: url.clone(),
            captured_at_ms,
            capture_lifetime_ms,
        };
        let req_ver = journal_version_required_by(&entry);
        prop_assert_eq!(req_ver, JOURNAL_VERSION_HTTP_FETCH_CAPTURE);
        prop_assert!(req_ver <= MAX_JOURNAL_VERSION);

        let encoded = serde_json::to_value(&entry);
        prop_assert!(encoded.is_ok());
        if let Ok(val) = encoded {
            let decoded: Result<JournalEntry, _> = serde_json::from_value(val);
            prop_assert!(decoded.is_ok());
            if let Ok(back) = decoded {
                prop_assert_eq!(back, entry);
            }
        }
    }

    #[test]
    fn prop_world_handle_http_fetch_sources_idempotency_and_ceiling(
        sources in proptest::collection::vec(http_fetch_source_strategy(), 1..=6),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        let Ok(rt) = rt else {
            return Ok(());
        };

        let result: anyhow::Result<()> = rt.block_on(async {
            let core = WorldCore::new("http-ws-prop-world", WorldLimits::default())?;
            let handle = WorldHandle::spawn(core);

            // Initially unset.
            assert_eq!(handle.http_fetch_sources().await?, None);

            // First declaration mutates state and returns true.
            let changed = handle.set_http_fetch_sources(Some(sources.clone())).await?;
            assert!(changed);
            assert_eq!(handle.http_fetch_sources().await?, Some(sources.clone()));

            // Re-declaring the identical set is an idempotent no-op (returns false).
            let unchanged = handle.set_http_fetch_sources(Some(sources.clone())).await?;
            assert!(!unchanged);

            // Clearing returns true, then a second clear returns false.
            let cleared = handle.set_http_fetch_sources(None).await?;
            assert!(cleared);
            assert_eq!(handle.http_fetch_sources().await?, None);
            let cleared_again = handle.set_http_fetch_sources(None).await?;
            assert!(!cleared_again);

            // Exceeding MAX_HTTP_FETCH_SOURCES is rejected cleanly.
            let oversized: Vec<HttpFetchSource> = (0..=MAX_HTTP_FETCH_SOURCES)
                .map(|i| HttpFetchSource {
                    entry: format!("h{i}.example.com"),
                    capture_lifetime_ms: None,
                })
                .collect();
            assert!(handle.set_http_fetch_sources(Some(oversized)).await.is_err());

            handle.shutdown().await?;
            Ok(())
        });
        prop_assert!(result.is_ok());
    }
}
