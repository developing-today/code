//! Property-based edge tests for `id_worlds::world_records` (Refs #20785).

use std::time::Duration;

use iroh::{
    Endpoint,
    endpoint::{RelayMode, presets},
    protocol::Router,
};
use iroh_blobs::{BlobsProtocol, store::mem::MemStore};
use iroh_docs::protocol::Docs;
use iroh_gossip::net::Gossip;
use proptest::prelude::*;
use serde_json::{Value, json};
use tempfile::TempDir;

use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::{
    ProgramPublishFact, RECORD_KEY_PREFIX, record_fact,
};
use id_worlds::world::Records;
use id_worlds::world_records::{
    RecordsStore, program_publish_facts, read_records, replicate,
};

struct LocalDocsNode {
    router: Router,
    endpoint: Endpoint,
    docs: Docs,
    blobs: iroh_blobs::api::Store,
}

impl LocalDocsNode {
    async fn try_spawn() -> Option<Self> {
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .ok()?;
        let blobs: iroh_blobs::api::Store = MemStore::new().into();
        let gossip = Gossip::builder().spawn(endpoint.clone());
        let docs = Docs::memory()
            .spawn(endpoint.clone(), blobs.clone(), gossip.clone())
            .await
            .ok()?;
        let router = Router::builder(endpoint.clone())
            .accept(iroh_docs::net::ALPN, docs.clone())
            .accept(iroh_blobs::ALPN, BlobsProtocol::new(&blobs, None))
            .accept(iroh_gossip::net::GOSSIP_ALPN, gossip)
            .spawn();
        Some(Self {
            router,
            endpoint,
            docs,
            blobs,
        })
    }

    async fn shutdown(self) {
        let _ = self.router.shutdown().await;
        self.endpoint.close().await;
    }
}

fn non_prefixed_key_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,24}".prop_filter("must not use publish prefix", |key| {
        !key.starts_with(RECORD_KEY_PREFIX)
    })
}

fn simple_json_value_strategy() -> impl Strategy<Value = Value> {
    prop_oneof![
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(|n| json!(n)),
        "[a-zA-Z0-9 _-]{0,32}".prop_map(Value::String),
        prop::collection::vec(any::<i32>(), 0..6).prop_map(|items| json!(items)),
    ]
}

fn program_identity_strategy() -> impl Strategy<Value = ProgramIdentity> {
    (
        "[0-9a-f]{64}",
        "[a-z][a-z0-9_-]{0,18}",
        0u64..10_000,
        "[0-9a-f]{64}",
    )
        .prop_map(|(author, name, version, content_hash)| ProgramIdentity {
            author,
            name,
            version,
            content_hash,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn program_publish_facts_ignores_non_prefixed_keys(
        entries in prop::collection::btree_map(
            non_prefixed_key_strategy(),
            simple_json_value_strategy(),
            0..12
        )
    ) {
        let facts = program_publish_facts(&entries)
            .map_err(|err| TestCaseError::fail(format!("unexpected error: {err:#}")))?;
        prop_assert!(facts.is_empty());
    }

    #[test]
    fn program_publish_facts_roundtrips_draft_facts_mixed_with_other_records(
        identities in prop::collection::vec(program_identity_strategy(), 1..=6),
        noise in prop::collection::btree_map(
            non_prefixed_key_strategy(),
            simple_json_value_strategy(),
            0..6
        )
    ) {
        let mut records: Records = noise;
        let mut expected = Vec::new();
        for identity in identities {
            let fact = ProgramPublishFact::draft(identity);
            record_fact(&mut records, &fact)
                .map_err(|err| TestCaseError::fail(format!("record_fact failed: {err:#}")))?;
            if !expected.contains(&fact) {
                expected.push(fact);
            }
        }
        let parsed = program_publish_facts(&records)
            .map_err(|err| TestCaseError::fail(format!("program_publish_facts failed: {err:#}")))?;
        prop_assert_eq!(parsed.len(), expected.len());
        for fact in &expected {
            prop_assert!(parsed.contains(fact));
        }
    }

    #[test]
    fn program_publish_facts_rejects_malformed_prefixed_values(
        suffix in "[a-zA-Z0-9/_-]{1,24}",
        bad_value in prop_oneof![
            Just(json!(null)),
            Just(json!("not-a-fact")),
            Just(json!(42)),
            Just(json!({ "state": "published" })),
            Just(json!({
                "program": {
                    "author": "0000000000000000000000000000000000000000000000000000000000000000",
                    "name": "demo",
                    "version": 1,
                    "content_hash": "1111111111111111111111111111111111111111111111111111111111111111"
                },
                "state": "published"
            })),
            Just(json!({
                "program": {
                    "author": "0000000000000000000000000000000000000000000000000000000000000000",
                    "name": "demo",
                    "version": 1,
                    "content_hash": "1111111111111111111111111111111111111111111111111111111111111111"
                },
                "state": "draft",
                "unexpected": true
            })),
        ]
    ) {
        let mut records = Records::new();
        records.insert(format!("{RECORD_KEY_PREFIX}{suffix}"), bad_value);
        prop_assert!(program_publish_facts(&records).is_err());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    #[test]
    fn records_store_open_recovers_corrupt_namespace_and_reconcile_roundtrips(
        corrupt_ns in "[^0-9a-zA-Z]{0,16}|not-a-namespace-[a-z0-9]{1,8}",
        first_batch in prop::collection::btree_map(
            "[a-z]{1,8}_a",
            simple_json_value_strategy(),
            0..5
        ),
        second_batch in prop::collection::btree_map(
            "[a-z]{1,8}_b",
            simple_json_value_strategy(),
            0..5
        )
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime failed: {err}")))?;
        rt.block_on(async {
            let Some(node) = LocalDocsNode::try_spawn().await else {
                return Ok(());
            };
            let dir = TempDir::new()
                .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
            let ns_path = dir.path().join("records.namespace");
            std::fs::write(&ns_path, corrupt_ns.as_bytes())
                .map_err(|err| TestCaseError::fail(format!("write corrupt ns failed: {err}")))?;

            let store = RecordsStore::open(&node.docs, Some(&ns_path))
                .await
                .map_err(|err| TestCaseError::fail(format!("RecordsStore::open failed: {err:#}")))?;
            let persisted = std::fs::read_to_string(&ns_path)
                .map_err(|err| TestCaseError::fail(format!("read rewritten ns failed: {err}")))?;
            prop_assert_eq!(persisted, store.namespace().to_string());

            let reopened = RecordsStore::open(&node.docs, Some(&ns_path))
                .await
                .map_err(|err| TestCaseError::fail(format!("RecordsStore reopen failed: {err:#}")))?;
            prop_assert_eq!(reopened.namespace(), store.namespace());

            store
                .reconcile(&first_batch)
                .await
                .map_err(|err| TestCaseError::fail(format!("first reconcile failed: {err:#}")))?;
            let doc = node
                .docs
                .open(store.namespace())
                .await
                .map_err(|err| TestCaseError::fail(format!("docs.open failed: {err:#}")))?
                .ok_or_else(|| TestCaseError::fail("reconciled doc missing from Docs"))?;
            let read_first = read_records(&doc, &node.blobs)
                .await
                .map_err(|err| TestCaseError::fail(format!("read_records first failed: {err:#}")))?;
            prop_assert_eq!(read_first, first_batch);

            store
                .reconcile(&second_batch)
                .await
                .map_err(|err| TestCaseError::fail(format!("second reconcile failed: {err:#}")))?;
            let read_second = read_records(&doc, &node.blobs)
                .await
                .map_err(|err| TestCaseError::fail(format!("read_records second failed: {err:#}")))?;
            prop_assert_eq!(read_second, second_batch);

            node.shutdown().await;
            Ok(())
        })?;
    }

    #[test]
    fn replicate_rejects_malformed_ticket_strings(
        bad_ticket in "[a-zA-Z0-9 _:-]{0,40}"
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime failed: {err}")))?;
        rt.block_on(async {
            let Some(node) = LocalDocsNode::try_spawn().await else {
                return Ok(());
            };
            let result = replicate(
                &node.docs,
                &node.blobs,
                &bad_ticket,
                Duration::from_millis(50),
            )
            .await;
            prop_assert!(result.is_err());
            node.shutdown().await;
            Ok(())
        })?;
    }
}
