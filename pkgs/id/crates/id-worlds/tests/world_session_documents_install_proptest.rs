//! Property-based integration tests for `world_session::documents` and
//! `world_session::install` session flows (Refs #20785).
//!
//! Exercises the public `run_session_with` driver over an in-memory `SessionIo`
//! transport and `iroh_blobs::store::mem::MemStore` to verify:
//! - Public document listing filtering (`.internal`, slashes, control chars),
//!   ascending lexicographic ordering, `prefix`/`after` pagination, and auth refusal.
//! - Single-document read enforcement for viewable extensions (`.md`, `.markdown`,
//!   `.txt`), UTF-8 validation, 64 KiB size cap, and missing-document refusal.
//! - Pre-join `install_begin` admin-token authorization, zero-byte rejection, and
//!   malformed 64-hex content-hash rejection.
//! - Joined non-builder `install_begin` non-oracular `actor_denied` refusal.

use std::collections::{BTreeSet, VecDeque};

use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::{
    Inbound, MAX_ADMIN_TOKEN_BYTES, SessionConfig, SessionIo, WorldService, run_session_with,
};
use iroh_blobs::api::Store;
use iroh_blobs::store::mem::MemStore;
use proptest::prelude::*;
use serde_json::{Value, json};

const MAX_DOCUMENT_BYTES: usize = 64 * 1024;

#[derive(Debug)]
struct ScriptedIo {
    inbound: VecDeque<Inbound>,
    outbound: Vec<String>,
}

impl ScriptedIo {
    fn from_frames(frames: Vec<Value>) -> Self {
        let mut inbound = VecDeque::with_capacity(frames.len() + 1);
        for frame in frames {
            inbound.push_back(Inbound::Text(frame.to_string()));
        }
        inbound.push_back(Inbound::Closed);
        Self {
            inbound,
            outbound: Vec::new(),
        }
    }

    fn parsed_outbound(&self) -> Result<Vec<Value>, String> {
        self.outbound
            .iter()
            .map(|raw| serde_json::from_str::<Value>(raw).map_err(|err| err.to_string()))
            .collect()
    }
}

impl SessionIo for ScriptedIo {
    async fn recv(&mut self) -> Inbound {
        self.inbound.pop_front().unwrap_or(Inbound::Closed)
    }

    async fn send(&mut self, frame: String) -> bool {
        self.outbound.push(frame);
        true
    }
}

async fn put_blob_tag(store: &Store, name: &str, bytes: Vec<u8>) -> Result<(), String> {
    let outcome = store
        .blobs()
        .add_bytes(bytes)
        .await
        .map_err(|err| err.to_string())?;
    store
        .tags()
        .set(name, outcome.hash)
        .await
        .map_err(|err| err.to_string())?;
    Ok(())
}

fn build_runtime() -> Result<tokio::runtime::Runtime, TestCaseError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn documents_session_filters_private_control_and_prefix_names_and_sorts_public_tags(
        stems in prop::collection::btree_set("[a-z0-9_-]{1,12}", 1..8),
        prefix_filter in prop::option::of("[a-z]"),
        after_idx in 0usize..8,
        ctrl_byte in 1u8..=0x1fu8,
    ) {
        let rt = build_runtime()?;
        let outcome: Result<(), TestCaseError> = rt.block_on(async move {
            let core = WorldCore::new("docs-list-world", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let world = WorldHandle::spawn(core);
            let (_, token) = world
                .issue("reader", WorldScopes::GUEST)
                .await
                .map_err(|err| TestCaseError::fail(format!("issue failed: {err}")))?;

            let store: Store = MemStore::new().into();
            let mut expected_public = BTreeSet::new();
            for stem in &stems {
                let md_name = format!("{stem}.md");
                put_blob_tag(&store, &md_name, format!("# {stem}").into_bytes())
                    .await
                    .map_err(TestCaseError::fail)?;
                expected_public.insert(md_name);
            }

            // Non-public tags must never appear in `documents` responses.
            let ctrl_name = format!("bad{}doc.md", char::from(ctrl_byte));
            for forbidden in [".hidden.md", "nested/file.md", "win\\file.txt", &ctrl_name] {
                put_blob_tag(&store, forbidden, b"secret".to_vec())
                    .await
                    .map_err(TestCaseError::fail)?;
            }

            let hub = WorldHub::single(
                WorldService::new(world, Some("admin-secret".to_owned()))
                    .with_blob_store(store),
            );

            let ordered_public: Vec<String> = expected_public.iter().cloned().collect();
            let after_filter = ordered_public.get(after_idx % ordered_public.len()).cloned();

            let mut io = ScriptedIo::from_frames(vec![json!({
                "type": "documents",
                "capability": token.expose(),
                "prefix": prefix_filter,
                "after": after_filter,
            })]);
            run_session_with(&hub, &mut io, SessionConfig::default()).await;

            let replies = io.parsed_outbound().map_err(TestCaseError::fail)?;
            prop_assert!(!replies.is_empty());
            let first = &replies[0];
            prop_assert_eq!(first.get("type").and_then(Value::as_str), Some("documents"));

            let names: Vec<String> = first
                .get("names")
                .and_then(Value::as_array)
                .ok_or_else(|| TestCaseError::fail("missing names array"))?
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| TestCaseError::fail("non-string document name"))
                })
                .collect::<Result<Vec<_>, _>>()?
                // `add_bytes` leaves an `auto-*` temp tag behind for every
                // planted blob; production's own session tests filter
                // those out of the listing comparison the same way.
                .into_iter()
                .filter(|name| !name.starts_with("auto-"))
                .collect();

            let expected: Vec<String> = expected_public
                .into_iter()
                .filter(|n| prefix_filter.as_deref().is_none_or(|p| n.starts_with(p)))
                .filter(|n| after_filter.as_deref().is_none_or(|a| n.as_str() > a))
                .collect();

            prop_assert_eq!(names, expected);

            // Invalid capability must be refused with join denied.
            let mut denied_io = ScriptedIo::from_frames(vec![json!({
                "type": "documents",
                "capability": "invalid-capability-token",
                "prefix": null,
                "after": null,
            })]);
            run_session_with(&hub, &mut denied_io, SessionConfig::default()).await;
            let denied_replies = denied_io.parsed_outbound().map_err(TestCaseError::fail)?;
            prop_assert!(!denied_replies.is_empty());
            prop_assert_eq!(
                denied_replies[0].get("type").and_then(Value::as_str),
                Some("error")
            );
            prop_assert_eq!(
                denied_replies[0].get("message").and_then(Value::as_str),
                Some("join denied")
            );
            Ok(())
        });
        outcome?;
    }

    #[test]
    fn document_session_enforces_viewable_extension_utf8_and_size_bounds(
        stem in "[a-z0-9_-]{1,12}",
        valid_ext in prop::sample::select(vec![".txt", ".TXT", ".md", ".MD", ".markdown"]),
        invalid_ext in prop::sample::select(vec![".bin", ".rs", ".json", ".toml"]),
        body in "[a-zA-Z0-9 ,.!?\n]{0,128}",
    ) {
        let rt = build_runtime()?;
        let outcome: Result<(), TestCaseError> = rt.block_on(async move {
            let core = WorldCore::new("doc-read-world", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let world = WorldHandle::spawn(core);
            let (_, token) = world
                .issue("reader", WorldScopes::GUEST)
                .await
                .map_err(|err| TestCaseError::fail(format!("issue failed: {err}")))?;

            let store: Store = MemStore::new().into();
            let valid_name = format!("{stem}{valid_ext}");
            let bad_ext_name = format!("{stem}{invalid_ext}");
            let binary_name = format!("{stem}_bin.txt");
            let oversized_name = format!("{stem}_big.txt");
            let missing_name = format!("{stem}_missing.md");

            put_blob_tag(&store, &valid_name, body.as_bytes().to_vec())
                .await
                .map_err(TestCaseError::fail)?;
            put_blob_tag(&store, &bad_ext_name, body.as_bytes().to_vec())
                .await
                .map_err(TestCaseError::fail)?;
            put_blob_tag(&store, &binary_name, vec![0xff, 0xfe, 0x00, 0x80])
                .await
                .map_err(TestCaseError::fail)?;
            put_blob_tag(&store, &oversized_name, vec![b'a'; MAX_DOCUMENT_BYTES + 1])
                .await
                .map_err(TestCaseError::fail)?;

            let hub = WorldHub::single(
                WorldService::new(world, None).with_blob_store(store),
            );

            // 1. Valid UTF-8 viewable document succeeds with exact metadata.
            let mut ok_io = ScriptedIo::from_frames(vec![json!({
                "type": "document",
                "capability": token.expose(),
                "name": valid_name,
            })]);
            run_session_with(&hub, &mut ok_io, SessionConfig::default()).await;
            let ok_replies = ok_io.parsed_outbound().map_err(TestCaseError::fail)?;
            prop_assert!(!ok_replies.is_empty());
            prop_assert_eq!(ok_replies[0].get("type").and_then(Value::as_str), Some("document"));
            prop_assert_eq!(
                ok_replies[0].get("size").and_then(Value::as_u64),
                u64::try_from(body.len()).ok()
            );
            prop_assert_eq!(
                ok_replies[0].get("text").and_then(Value::as_str),
                Some(body.as_str())
            );

            // 2. Non-viewable extension is rejected.
            let mut bad_ext_io = ScriptedIo::from_frames(vec![json!({
                "type": "document",
                "capability": token.expose(),
                "name": bad_ext_name,
            })]);
            run_session_with(&hub, &mut bad_ext_io, SessionConfig::default()).await;
            let bad_ext_replies = bad_ext_io.parsed_outbound().map_err(TestCaseError::fail)?;
            prop_assert_eq!(
                bad_ext_replies.first().and_then(|v| v.get("message")).and_then(Value::as_str),
                Some("document name must be a public .txt, .md, or .markdown tag")
            );

            // 3. Binary (non-UTF-8) document is rejected.
            let mut bin_io = ScriptedIo::from_frames(vec![json!({
                "type": "document",
                "capability": token.expose(),
                "name": binary_name,
            })]);
            run_session_with(&hub, &mut bin_io, SessionConfig::default()).await;
            let bin_replies = bin_io.parsed_outbound().map_err(TestCaseError::fail)?;
            prop_assert_eq!(
                bin_replies.first().and_then(|v| v.get("message")).and_then(Value::as_str),
                Some("document is not valid UTF-8 text")
            );

            // 4. Oversized document (> 64 KiB) is rejected.
            let mut big_io = ScriptedIo::from_frames(vec![json!({
                "type": "document",
                "capability": token.expose(),
                "name": oversized_name,
            })]);
            run_session_with(&hub, &mut big_io, SessionConfig::default()).await;
            let big_replies = big_io.parsed_outbound().map_err(TestCaseError::fail)?;
            prop_assert_eq!(
                big_replies.first().and_then(|v| v.get("message")).and_then(Value::as_str),
                Some("document exceeds the 64 KiB SSH viewing limit")
            );

            // 5. Missing viewable document is rejected.
            let mut miss_io = ScriptedIo::from_frames(vec![json!({
                "type": "document",
                "capability": token.expose(),
                "name": missing_name,
            })]);
            run_session_with(&hub, &mut miss_io, SessionConfig::default()).await;
            let miss_replies = miss_io.parsed_outbound().map_err(TestCaseError::fail)?;
            prop_assert_eq!(
                miss_replies.first().and_then(|v| v.get("message")).and_then(Value::as_str),
                Some("document not found")
            );
            Ok(())
        });
        outcome?;
    }

    #[test]
    fn install_begin_prejoin_rejects_bad_admin_token_zero_bytes_and_malformed_hash(
        wrong_token in "[a-zA-Z0-9_-]{1,32}",
        bad_hash in "[g-zG-Z0-9]{1,63}",
        seed in any::<u64>(),
    ) {
        prop_assume!(wrong_token != "correct-admin-secret");
        let rt = build_runtime()?;
        let outcome: Result<(), TestCaseError> = rt.block_on(async move {
            let core = WorldCore::new("install-prejoin-world", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let world = WorldHandle::spawn(core);
            let hub = WorldHub::single(WorldService::new(
                world,
                Some("correct-admin-secret".to_owned()),
            ));

            // 1. Wrong admin token is denied.
            let mut bad_tok_io = ScriptedIo::from_frames(vec![json!({
                "type": "install_begin",
                "admin_token": wrong_token,
                "total_bytes": 64,
                "module_hash": null,
                "seed": seed,
            })]);
            run_session_with(&hub, &mut bad_tok_io, SessionConfig::default()).await;
            let bad_tok_replies = bad_tok_io.parsed_outbound().map_err(TestCaseError::fail)?;
            prop_assert_eq!(
                bad_tok_replies.first().and_then(|v| v.get("type")).and_then(Value::as_str),
                Some("error")
            );
            prop_assert_eq!(
                bad_tok_replies.first().and_then(|v| v.get("message")).and_then(Value::as_str),
                Some("module install denied")
            );

            // 2. Oversized admin token (> MAX_ADMIN_TOKEN_BYTES) is denied.
            let oversized_token = "a".repeat(MAX_ADMIN_TOKEN_BYTES + 1);
            let mut over_tok_io = ScriptedIo::from_frames(vec![json!({
                "type": "install_begin",
                "admin_token": oversized_token,
                "total_bytes": 64,
                "module_hash": null,
                "seed": seed,
            })]);
            run_session_with(&hub, &mut over_tok_io, SessionConfig::default()).await;
            let over_tok_replies = over_tok_io.parsed_outbound().map_err(TestCaseError::fail)?;
            prop_assert_eq!(
                over_tok_replies.first().and_then(|v| v.get("message")).and_then(Value::as_str),
                Some("module install denied")
            );

            // 3. Valid admin token with total_bytes == 0 is rejected.
            let mut zero_io = ScriptedIo::from_frames(vec![json!({
                "type": "install_begin",
                "admin_token": "correct-admin-secret",
                "total_bytes": 0,
                "module_hash": null,
                "seed": seed,
            })]);
            run_session_with(&hub, &mut zero_io, SessionConfig::default()).await;
            let zero_replies = zero_io.parsed_outbound().map_err(TestCaseError::fail)?;
            prop_assert_eq!(
                zero_replies.first().and_then(|v| v.get("message")).and_then(Value::as_str),
                Some("invalid module size or content hash")
            );

            // 4. Valid admin token with malformed module_hash is rejected.
            let mut hash_io = ScriptedIo::from_frames(vec![json!({
                "type": "install_begin",
                "admin_token": "correct-admin-secret",
                "total_bytes": 64,
                "module_hash": bad_hash,
                "seed": seed,
            })]);
            run_session_with(&hub, &mut hash_io, SessionConfig::default()).await;
            let hash_replies = hash_io.parsed_outbound().map_err(TestCaseError::fail)?;
            prop_assert_eq!(
                hash_replies.first().and_then(|v| v.get("message")).and_then(Value::as_str),
                Some("invalid module size or content hash")
            );
            Ok(())
        });
        outcome?;
    }

    #[test]
    fn install_begin_joined_non_builder_receives_non_oracular_actor_denied(
        total_bytes in 1usize..4096,
        seed in any::<u64>(),
    ) {
        let rt = build_runtime()?;
        let outcome: Result<(), TestCaseError> = rt.block_on(async move {
            let core = WorldCore::new("install-joined-world", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let world = WorldHandle::spawn(core);
            let (_, guest_token) = world
                .issue("guest-user", WorldScopes::GUEST)
                .await
                .map_err(|err| TestCaseError::fail(format!("issue failed: {err}")))?;
            let hub = WorldHub::single(WorldService::new(world, None));

            let mut io = ScriptedIo::from_frames(vec![
                json!({
                    "type": "join",
                    "capability": guest_token.expose(),
                }),
                json!({
                    "type": "install_begin",
                    "total_bytes": total_bytes,
                    "module_hash": null,
                    "seed": seed,
                }),
            ]);
            run_session_with(&hub, &mut io, SessionConfig::default()).await;

            let replies = io.parsed_outbound().map_err(TestCaseError::fail)?;
            let denial = replies.iter().find(|frame| {
                frame.get("type").and_then(Value::as_str) == Some("error")
                    && frame.get("code").and_then(Value::as_str) == Some("actor_denied")
            });
            prop_assert!(
                denial.is_some(),
                "expected actor_denied error frame in replies: {:?}",
                replies
            );
            if let Some(frame) = denial {
                prop_assert_eq!(
                    frame.get("message").and_then(Value::as_str),
                    Some("module install denied")
                );
            }
            Ok(())
        });
        outcome?;
    }
}
