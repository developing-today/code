//! Property-based integration tests for `id_worlds::world_native::graph_dispatch`.
//!
//! Exercises pre-worker admission gates, sensitivity and alias-binding checks,
//! ordered-cache isolation on denied turns, paged-dispatch eligibility and
//! replay receipt verification, and `Debug` redaction invariants.

use std::cell::Cell;

use anyhow::{Context, Result};
use ed25519_dalek::SigningKey;
use id_caps::query_policy::QuerySensitivity;
use id_core::portable_graph::{cid, file, validate};
use id_store::ordered_cache::OrderedCache;
use id_worlds::program_bundle::{
    CapabilityReleaseInputs, ProgramBundle, ProgramSpec, export_with_capability_release,
    release_manifest_identity,
};
use id_worlds::world_caps::MAX_EVENT_BYTES;
use id_worlds::world_native::graph_dispatch::{Launch, Output};
use id_worlds::world_native::graph_pages::{Grant as PageGrant, Journal as PageJournal, Snapshot};
use id_worlds::world_native::graph_reads::{Grant as ReadGrant, Limits};
use id_worlds::world_native::{NativeLimits, NativeProgram};
use proptest::prelude::*;
use serde_json::{Value, json};

fn build_signed_bundle(
    payload: Vec<u8>,
    app: &str,
    capability: Option<&str>,
    key_byte: u8,
) -> Result<ProgramBundle> {
    let requested = capability
        .map(|cap| [cap.to_owned()].into_iter().collect())
        .unwrap_or_default();
    let signed = export_with_capability_release(
        payload,
        ProgramSpec {
            name: app,
            version: 1,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        CapabilityReleaseInputs {
            requested,
            ..Default::default()
        },
        &SigningKey::from_bytes(&[key_byte; 32]),
    )?;
    Ok(ProgramBundle::decode(&signed.to_bytes())?)
}

fn default_limits() -> Limits {
    Limits {
        object: 1 << 20,
        in_flight: 1 << 20,
        bandwidth: 1 << 20,
        input: 1 << 20,
        output: 1 << 20,
        effects: 4,
    }
}

fn make_read_grant<'a>(
    bundle: &'a ProgramBundle,
    object: &'a str,
    file_val: &'a Value,
    active: &'a dyn Fn() -> bool,
) -> Result<ReadGrant<'a>> {
    let manifest = bundle.manifest();
    Ok(ReadGrant {
        object,
        file: file_val,
        publisher: &manifest.author,
        app: &manifest.name,
        build_sha256: manifest
            .payload_sha256
            .as_deref()
            .context("missing build")?,
        policy: "viewer-v1",
        active,
        observe: &|_, _| {},
        limits: default_limits(),
    })
}

fn prop_err<E: std::fmt::Display>(err: E) -> TestCaseError {
    TestCaseError::fail(format!("{err}"))
}

fn non_public_sensitivity() -> impl Strategy<Value = Option<QuerySensitivity>> {
    prop_oneof![
        Just(None),
        Just(Some(QuerySensitivity::S1)),
        Just(Some(QuerySensitivity::S2)),
        Just(Some(QuerySensitivity::S3)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn admission_gate_rejects_mismatched_identity_capability_format_and_oversize_input(
        key_byte in 1u8..=254,
        seed in any::<u64>(),
        app_suffix in "[a-z0-9]{1,8}",
        bad_cap in prop_oneof![
            Just(""),
            Just("*"),
            Just("graph"),
            Just("graph.read"),
            Just("graph.get.extra"),
            Just("http.fetch"),
        ],
        tail in prop::collection::vec(any::<u8>(), 0..=24),
        oversize_delta in 1usize..=64,
    ) {
        let app = format!("app-{app_suffix}");
        let mut elf_payload = b"\x7fELF".to_vec();
        elf_payload.extend_from_slice(&tail);

        let content = cid(b"graph-body");
        let file_val = file(&content, 10, "text", &[], "text").map_err(prop_err)?;
        let active_true = || true;
        let allow_public = |_: &str| Some(QuerySensitivity::S0);

        // 1. Non-exact capability declaration is denied before fetch.
        let bad_cap_bundle =
            build_signed_bundle(elf_payload.clone(), &app, Some(bad_cap), key_byte)
                .map_err(prop_err)?;
        let bad_cap_pin = release_manifest_identity(&bad_cap_bundle.record().manifest);
        let bad_cap_launch = Launch {
            bundle: &bad_cap_bundle,
            manifest_sha256: &bad_cap_pin,
            classify: &allow_public,
            limits: NativeLimits::default(),
            seed,
            input: "inspect",
        };
        let bad_cap_grant =
            make_read_grant(&bad_cap_bundle, &content, &file_val, &active_true).map_err(prop_err)?;
        let calls = Cell::new(0usize);
        let res = NativeProgram::dispatch_graph(&bad_cap_launch, &bad_cap_grant, |_, _| {
            calls.set(calls.get().saturating_add(1));
            Ok(None)
        });
        prop_assert_eq!(calls.get(), 0);
        let err = res.err().ok_or_else(|| TestCaseError::fail("expected admission denial"))?;
        prop_assert_eq!(format!("{err}"), "native graph admission denied");

        // 2. Non-ELF payload (Wasm header) is denied before fetch.
        let mut wasm_payload = b"\0asm\x01\0\0\0".to_vec();
        wasm_payload.extend_from_slice(&tail);
        let wasm_bundle =
            build_signed_bundle(wasm_payload, &app, Some("graph.get"), key_byte)
                .map_err(prop_err)?;
        let wasm_pin = release_manifest_identity(&wasm_bundle.record().manifest);
        let wasm_launch = Launch {
            bundle: &wasm_bundle,
            manifest_sha256: &wasm_pin,
            classify: &allow_public,
            limits: NativeLimits::default(),
            seed,
            input: "inspect",
        };
        let wasm_grant =
            make_read_grant(&wasm_bundle, &content, &file_val, &active_true).map_err(prop_err)?;
        let res = NativeProgram::dispatch_graph(&wasm_launch, &wasm_grant, |_, _| {
            calls.set(calls.get().saturating_add(1));
            Ok(None)
        });
        prop_assert_eq!(calls.get(), 0);
        let err = res.err().ok_or_else(|| TestCaseError::fail("expected non-ELF denial"))?;
        prop_assert_eq!(format!("{err}"), "native graph admission denied");

        // 3. Valid ELF bundle with mismatched publisher, app, build, pin, or oversize input.
        let valid_bundle =
            build_signed_bundle(elf_payload, &app, Some("graph.get"), key_byte).map_err(prop_err)?;
        let valid_pin = release_manifest_identity(&valid_bundle.record().manifest);
        let base_grant =
            make_read_grant(&valid_bundle, &content, &file_val, &active_true).map_err(prop_err)?;
        let base_launch = Launch {
            bundle: &valid_bundle,
            manifest_sha256: &valid_pin,
            classify: &allow_public,
            limits: NativeLimits::default(),
            seed,
            input: "inspect",
        };

        let wrong_publisher = ReadGrant {
            publisher: "wrong-publisher",
            ..base_grant
        };
        let wrong_app = ReadGrant {
            app: "wrong-app",
            ..base_grant
        };
        let wrong_build_hex = "0".repeat(64);
        let wrong_build = ReadGrant {
            build_sha256: &wrong_build_hex,
            ..base_grant
        };
        for tampered_grant in [&wrong_publisher, &wrong_app, &wrong_build] {
            let res = NativeProgram::dispatch_graph(&base_launch, tampered_grant, |_, _| {
                calls.set(calls.get().saturating_add(1));
                Ok(None)
            });
            prop_assert_eq!(calls.get(), 0);
            let err = res.err().ok_or_else(|| TestCaseError::fail("expected grant mismatch denial"))?;
            prop_assert_eq!(format!("{err}"), "native graph admission denied");
        }

        let wrong_pin_launch = Launch {
            manifest_sha256: base_grant.build_sha256,
            ..base_launch
        };
        let res = NativeProgram::dispatch_graph(&wrong_pin_launch, &base_grant, |_, _| {
            calls.set(calls.get().saturating_add(1));
            Ok(None)
        });
        prop_assert_eq!(calls.get(), 0);
        let err = res.err().ok_or_else(|| TestCaseError::fail("expected pin mismatch denial"))?;
        prop_assert_eq!(format!("{err}"), "native graph admission denied");

        let oversize_input = "x".repeat(MAX_EVENT_BYTES.saturating_add(oversize_delta));
        let oversize_launch = Launch {
            input: &oversize_input,
            ..base_launch
        };
        let res = NativeProgram::dispatch_graph(&oversize_launch, &base_grant, |_, _| {
            calls.set(calls.get().saturating_add(1));
            Ok(None)
        });
        prop_assert_eq!(calls.get(), 0);
        let err = res.err().ok_or_else(|| TestCaseError::fail("expected oversize input denial"))?;
        prop_assert_eq!(format!("{err}"), "native graph admission denied");
    }

    #[test]
    fn classification_binding_and_alias_withholding_refuse_before_source_or_cache(
        body in prop::collection::vec(any::<u8>(), 1..=64),
        seed in any::<u64>(),
        use_descriptor_as_object in any::<bool>(),
        withheld_level in non_public_sensitivity(),
    ) {
        let bundle =
            build_signed_bundle(b"\x7fELFfixture".to_vec(), "core-graph", Some("graph.get"), 7)
                .map_err(prop_err)?;
        let pin = release_manifest_identity(&bundle.record().manifest);
        let content = cid(&body);
        let body_len = u64::try_from(body.len()).map_err(prop_err)?;
        let file_val = file(&content, body_len, "text", &[], "text").map_err(prop_err)?;
        let descriptor = validate(&file_val).map_err(prop_err)?;
        let (requested, companion) = if use_descriptor_as_object {
            (descriptor.as_str(), content.as_str())
        } else {
            (content.as_str(), descriptor.as_str())
        };

        let active_true = || true;
        let active_false = || false;
        let allow_public = |_: &str| Some(QuerySensitivity::S0);
        let calls = Cell::new(0usize);

        // 1. Inactive grant is denied before fetch.
        let inactive_grant =
            make_read_grant(&bundle, requested, &file_val, &active_false).map_err(prop_err)?;
        let public_launch = Launch {
            bundle: &bundle,
            manifest_sha256: &pin,
            classify: &allow_public,
            limits: NativeLimits::default(),
            seed,
            input: "inspect",
        };
        let res = NativeProgram::dispatch_graph(&public_launch, &inactive_grant, |_, _| {
            calls.set(calls.get().saturating_add(1));
            Ok(None)
        });
        prop_assert_eq!(calls.get(), 0);
        let err = res.err().ok_or_else(|| TestCaseError::fail("expected inactive denial"))?;
        prop_assert_eq!(format!("{err}"), "graph read denied");

        // 2. Non-public classification on requested object is denied before fetch.
        let deny_requested = |_: &str| withheld_level;
        let active_grant =
            make_read_grant(&bundle, requested, &file_val, &active_true).map_err(prop_err)?;
        let denied_launch = Launch {
            classify: &deny_requested,
            ..public_launch
        };
        let res = NativeProgram::dispatch_graph(&denied_launch, &active_grant, |_, _| {
            calls.set(calls.get().saturating_add(1));
            Ok(None)
        });
        prop_assert_eq!(calls.get(), 0);
        let err = res.err().ok_or_else(|| TestCaseError::fail("expected sensitivity denial"))?;
        prop_assert_eq!(format!("{err}"), "graph read denied");

        // 3. Unbound object ID (neither content nor descriptor) is refused before fetch.
        let unrelated = cid(b"unrelated-graph-object");
        let unbound_grant =
            make_read_grant(&bundle, &unrelated, &file_val, &active_true).map_err(prop_err)?;
        let res = NativeProgram::dispatch_graph(&public_launch, &unbound_grant, |_, _| {
            calls.set(calls.get().saturating_add(1));
            Ok(None)
        });
        prop_assert_eq!(calls.get(), 0);
        let err = res.err().ok_or_else(|| TestCaseError::fail("expected unbound refusal"))?;
        prop_assert_eq!(format!("{err}"), "unbound graph file");

        // 4. Malformed descriptor fails validation before fetch.
        let malformed = json!({"not_a_descriptor": true});
        let malformed_grant =
            make_read_grant(&bundle, requested, &malformed, &active_true).map_err(prop_err)?;
        let res = NativeProgram::dispatch_graph(&public_launch, &malformed_grant, |_, _| {
            calls.set(calls.get().saturating_add(1));
            Ok(None)
        });
        prop_assert_eq!(calls.get(), 0);
        prop_assert!(res.is_err());

        // 5. Withheld companion alias stops both direct and cached dispatch before I/O,
        // leaving any cached binary row untouched.
        let withhold_companion = |id: &str| {
            if id == companion {
                withheld_level
            } else {
                Some(QuerySensitivity::S0)
            }
        };
        let alias_launch = Launch {
            classify: &withhold_companion,
            ..public_launch
        };
        let res = NativeProgram::dispatch_graph(&alias_launch, &active_grant, |_, _| {
            calls.set(calls.get().saturating_add(1));
            Ok(None)
        });
        prop_assert_eq!(calls.get(), 0);
        let err = res.err().ok_or_else(|| TestCaseError::fail("expected alias withdrawal"))?;
        prop_assert_eq!(format!("{err}"), "graph admission withdrawn");

        let dir = tempfile::tempdir().map_err(prop_err)?;
        let cache = OrderedCache::open(&dir.path().join("graph.redb"), 1 << 20).map_err(prop_err)?;
        let key = serde_json::to_string(&["id.ordered/v1", "viewer-v1", "public", &content])
            .map_err(prop_err)?;
        let mut stored = Vec::with_capacity(body.len().saturating_add(1));
        stored.push(0);
        stored.extend_from_slice(&body);
        cache.put(&key, &stored).map_err(prop_err)?;

        let cached_res =
            NativeProgram::dispatch_cached_graph(&alias_launch, &active_grant, &cache);
        let cached_err = cached_res
            .err()
            .ok_or_else(|| TestCaseError::fail("expected cached alias withdrawal"))?;
        prop_assert_eq!(format!("{cached_err}"), "graph admission withdrawn");
        prop_assert_eq!(cache.get(&key).map_err(prop_err)?, Some(stored));
    }

    #[test]
    fn paged_dispatch_enforces_admission_visibility_and_replay_receipt_before_worker(
        item_count in 1usize..=6,
        seed in any::<u64>(),
        query_term in "[a-z0-9]{1,12}",
        tampered_receipt in "[0-9a-f]{1,32}",
        withheld_level in non_public_sensitivity(),
    ) {
        let bundle =
            build_signed_bundle(b"\x7fELFfixture".to_vec(), "page-reader", Some("graph.get"), 11)
                .map_err(prop_err)?;
        let pin = release_manifest_identity(&bundle.record().manifest);
        let manifest = bundle.manifest();
        let build = manifest
            .payload_sha256
            .as_deref()
            .ok_or_else(|| TestCaseError::fail("missing payload_sha256"))?;

        let query = format!("search:{query_term}");
        let ids: Vec<String> = (0..item_count)
            .map(|idx| cid(&idx.to_be_bytes()))
            .collect();
        let snapshot = Snapshot::pin(&query, ids, item_count).map_err(prop_err)?;
        let object = snapshot.reference();

        let visible_true = |_: &str| true;
        let visible_false = |_: &str| false;
        let allow_public = |_: &str| Some(QuerySensitivity::S0);
        let deny_public = |_: &str| withheld_level;

        let base_grant = PageGrant {
            snapshot: &snapshot,
            object,
            publisher: &manifest.author,
            app: &manifest.name,
            build_sha256: build,
            policy: "viewer-v1",
            visible: &visible_true,
            max_page: 2,
            limits: default_limits(),
        };
        let base_launch = Launch {
            bundle: &bundle,
            manifest_sha256: &pin,
            classify: &allow_public,
            limits: NativeLimits::default(),
            seed,
            input: "pages",
        };

        // 1. Mismatched manifest pin is rejected before visibility or worker start.
        let bad_pin_launch = Launch {
            manifest_sha256: build,
            ..base_launch
        };
        let res = NativeProgram::dispatch_graph_pages(&bad_pin_launch, &base_grant, None);
        let err = res.err().ok_or_else(|| TestCaseError::fail("expected paged pin denial"))?;
        prop_assert_eq!(format!("{err}"), "native graph admission denied");

        // 2. Invisible root object is rejected with graph projection denied.
        let hidden_grant = PageGrant {
            visible: &visible_false,
            ..base_grant
        };
        let res = NativeProgram::dispatch_graph_pages(&base_launch, &hidden_grant, None);
        let err = res.err().ok_or_else(|| TestCaseError::fail("expected visibility denial"))?;
        prop_assert_eq!(format!("{err}"), "graph projection denied");

        // 3. Non-public root object is rejected with graph projection denied.
        let non_public_launch = Launch {
            classify: &deny_public,
            ..base_launch
        };
        let res = NativeProgram::dispatch_graph_pages(&non_public_launch, &base_grant, None);
        let err = res.err().ok_or_else(|| TestCaseError::fail("expected sensitivity denial"))?;
        prop_assert_eq!(format!("{err}"), "graph projection denied");

        // 4. Replay with mismatched receipt fails before Session::open / worker launch.
        let empty_journal = PageJournal::default();
        let res = NativeProgram::dispatch_graph_pages(
            &base_launch,
            &base_grant,
            Some((&empty_journal, tampered_receipt.as_str())),
        );
        let err = res.err().ok_or_else(|| TestCaseError::fail("expected receipt mismatch"))?;
        prop_assert_eq!(format!("{err}"), "wrong graph receipt");
    }

    #[test]
    fn launch_and_output_debug_redact_all_sensitive_fields(
        seed in any::<u64>(),
        input_tag in "[a-z0-9]{4,16}",
        view_tag in "[a-z0-9]{4,16}",
        snap_tag in "[a-z0-9]{4,16}",
        rec_tag in "[a-z0-9]{4,16}",
        rcpt_tag in "[a-z0-9]{4,16}",
    ) {
        let bundle =
            build_signed_bundle(b"\x7fELFfixture".to_vec(), "core-graph", Some("graph.get"), 3)
                .map_err(prop_err)?;
        let pin = release_manifest_identity(&bundle.record().manifest);
        let allow_public = |_: &str| Some(QuerySensitivity::S0);
        let input = format!("secret-input-{input_tag}");
        let launch = Launch {
            bundle: &bundle,
            manifest_sha256: &pin,
            classify: &allow_public,
            limits: NativeLimits::default(),
            seed,
            input: &input,
        };
        let launch_dbg = format!("{launch:?}");
        prop_assert_eq!(launch_dbg.as_str(), "Launch { .. }");
        prop_assert!(!launch_dbg.contains(&pin));
        prop_assert!(!launch_dbg.contains(&input));

        let output = Output {
            view: format!("secret-view-{view_tag}"),
            snapshot: Some(format!("secret-snap-{snap_tag}")),
            records: Some(format!("secret-rec-{rec_tag}")),
            receipt: format!("secret-rcpt-{rcpt_tag}"),
        };
        let output_dbg = format!("{output:?}");
        prop_assert_eq!(output_dbg.as_str(), "Output { .. }");
        prop_assert!(!output_dbg.contains(&output.view));
        prop_assert!(!output_dbg.contains(&output.receipt));
    }
}
