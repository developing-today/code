//! Property-based audit suite for [`id_store::lens_catalog`] (#22021, #23177, #4405).
//!
//! Covers invariants beyond single-step rename round-trips:
//! 1. Multi-step `SchemaPlan` (`Rename`, `Wrap`, `Add`) publish, canonical
//!    encode/decode, and bidirectional (`from -> to` and `to -> from`) graph
//!    translation through [`LensCatalog::load_graph`].
//! 2. Idempotent re-publish state preservation and strict zero-write refusal
//!    on conflicting or reversed schema pairs.
//! 3. Backend commit hash-mismatch atomicity (catalog unchanged on
//!    [`CatalogError::BackendMismatch`]) and partial read-failure propagation.
//! 4. Strict byte-lexicographic `entries()` ordering and canonical CBOR
//!    rejection of swapped, duplicate, self-edge, and wrong-arity entries.
//! 5. Rejection of invalid schema IDs, non-32-byte digests, and arbitrary
//!    fuzz byte slices in [`LensCatalog::decode`] without panicking.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::id_shape::{ContentId, HashProfile, Id};
use id_core::schema_lens::{AddLens, RenameLens, SchemaPlan, SchemaStep, WrapLens};
use id_core::schema_lens_graph::{GraphError, plan_blob};
use id_store::content_store::BlobBackend;
use id_store::lens_catalog::{CATALOG_VERSION, CatalogEntry, CatalogError, LensCatalog};
use iroh_blobs::Hash;
use proptest::prelude::*;
use serde_json::json;

#[derive(Debug, Default)]
struct AuditBackend {
    blobs: Mutex<BTreeMap<[u8; 32], Vec<u8>>>,
    commit_calls: AtomicUsize,
    forge_commit_hash: AtomicBool,
    fail_read_on_call: AtomicUsize,
    read_calls: AtomicUsize,
}

impl AuditBackend {
    fn commit_count(&self) -> usize {
        self.commit_calls.load(Ordering::SeqCst)
    }

    fn set_forge_commit_hash(&self, forge: bool) {
        self.forge_commit_hash.store(forge, Ordering::SeqCst);
    }

    fn set_fail_read_on_call(&self, call_index_1_based: usize) {
        self.fail_read_on_call
            .store(call_index_1_based, Ordering::SeqCst);
    }
}

impl BlobBackend for AuditBackend {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        let guard = self
            .blobs
            .lock()
            .map_err(|_err| anyhow::anyhow!("audit backend lock poisoned"))?;
        Ok(guard.contains_key(hash.as_bytes()))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        let current_call = self.read_calls.fetch_add(1, Ordering::SeqCst) + 1;
        let fail_target = self.fail_read_on_call.load(Ordering::SeqCst);
        if fail_target != 0 && current_call == fail_target {
            return Err(anyhow::anyhow!("injected read failure"));
        }
        let guard = self
            .blobs
            .lock()
            .map_err(|_err| anyhow::anyhow!("audit backend lock poisoned"))?;
        Ok(guard.get(hash.as_bytes()).cloned())
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        self.commit_calls.fetch_add(1, Ordering::SeqCst);
        let hash = Hash::new(&bytes);
        let mut guard = self
            .blobs
            .lock()
            .map_err(|_err| anyhow::anyhow!("audit backend lock poisoned"))?;
        guard.insert(*hash.as_bytes(), bytes);
        if self.forge_commit_hash.load(Ordering::SeqCst) {
            let mut forged = *hash.as_bytes();
            forged[0] ^= 0xFF;
            return Ok(Hash::from_bytes(forged));
        }
        Ok(hash)
    }
}

fn run_async<F>(future: F) -> Result<F::Output, TestCaseError>
where
    F: Future,
{
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
    Ok(runtime.block_on(future))
}

fn schema_id(tag: u32) -> Result<ContentId, TestCaseError> {
    let label = format!("audit-schema-v{tag}");
    ContentId::of_bytes(HashProfile::RawBlake3_256, label.as_bytes())
        .map_err(|err| TestCaseError::fail(format!("schema id failed: {err:?}")))
}

fn multi_step_plan(
    old_field: &str,
    mid_field: &str,
    wrapper_field: &str,
    extra_field: &str,
    default_num: i64,
) -> Result<SchemaPlan, TestCaseError> {
    let rename = RenameLens::new(old_field, mid_field)
        .map_err(|err| TestCaseError::fail(format!("rename lens failed: {err:?}")))?;
    let wrap = WrapLens::new(mid_field, wrapper_field)
        .map_err(|err| TestCaseError::fail(format!("wrap lens failed: {err:?}")))?;
    let add = AddLens::new(extra_field, json!(default_num))
        .map_err(|err| TestCaseError::fail(format!("add lens failed: {err:?}")))?;
    SchemaPlan::new(vec![
        SchemaStep::Rename(rename),
        SchemaStep::Wrap(wrap),
        SchemaStep::Add(add),
    ])
    .map_err(|err| TestCaseError::fail(format!("schema plan failed: {err:?}")))
}

fn simple_rename_plan(old_field: &str, new_field: &str) -> Result<SchemaPlan, TestCaseError> {
    let rename = RenameLens::new(old_field, new_field)
        .map_err(|err| TestCaseError::fail(format!("rename lens failed: {err:?}")))?;
    SchemaPlan::new(vec![SchemaStep::Rename(rename)])
        .map_err(|err| TestCaseError::fail(format!("schema plan failed: {err:?}")))
}

fn key_bytes(entry: &CatalogEntry) -> (Vec<u8>, Vec<u8>) {
    (
        Id::Content(entry.from).to_bytes(),
        Id::Content(entry.to).to_bytes(),
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_multi_step_plans_and_bidirectional_graph_translation(
        from_tag in 1u32..500,
        delta in 1u32..500,
        payload_val in -10_000i64..10_000,
        default_num in -1_000i64..1_000,
    ) {
        let from_id = schema_id(from_tag)?;
        let to_id = schema_id(from_tag + delta)?;
        let plan = multi_step_plan("alpha", "beta", "envelope", "meta", default_num)?;
        let (expected_plan_hash, expected_wire) = plan_blob(&plan)
            .map_err(|err| TestCaseError::fail(format!("plan_blob failed: {err:?}")))?;
        let expected_blob = *Hash::new(&expected_wire).as_bytes();

        let backend = AuditBackend::default();
        let mut catalog = LensCatalog::new();
        let entry = run_async(catalog.publish(&backend, &from_id, &to_id, &plan))?
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err:?}")))?;

        prop_assert_eq!(entry.from, from_id);
        prop_assert_eq!(entry.to, to_id);
        prop_assert_eq!(entry.plan_hash, expected_plan_hash);
        prop_assert_eq!(entry.blob, expected_blob);
        prop_assert_eq!(catalog.len(), 1);
        prop_assert!(!catalog.is_empty());

        let encoded = catalog
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err:?}")))?;
        let decoded = LensCatalog::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err:?}")))?;
        prop_assert_eq!(&decoded, &catalog);

        let graph = run_async(decoded.load_graph(&backend))?
            .map_err(|err| TestCaseError::fail(format!("load_graph failed: {err:?}")))?;

        let input = json!({ "alpha": payload_val });
        let projected = graph
            .translate(&from_id, &to_id, &input)
            .map_err(|err| TestCaseError::fail(format!("forward translate failed: {err:?}")))?;
        prop_assert_eq!(
            &projected,
            &json!({ "envelope": { "beta": payload_val }, "meta": default_num })
        );

        let reversed = graph
            .translate(&to_id, &from_id, &projected)
            .map_err(|err| TestCaseError::fail(format!("reverse translate failed: {err:?}")))?;
        prop_assert_eq!(reversed, input);
    }

    #[test]
    fn prop_idempotent_republish_and_zero_write_conflict_refusal(
        from_tag in 1u32..500,
        delta in 1u32..500,
        repeats in 1usize..=4,
    ) {
        let from_id = schema_id(from_tag)?;
        let to_id = schema_id(from_tag + delta)?;
        let plan_a = simple_rename_plan("src_a", "dst_a")?;
        let plan_b = simple_rename_plan("src_b", "dst_b")?;

        let backend = AuditBackend::default();
        let mut catalog = LensCatalog::new();
        let first = run_async(catalog.publish(&backend, &from_id, &to_id, &plan_a))?
            .map_err(|err| TestCaseError::fail(format!("initial publish failed: {err:?}")))?;
        let baseline_bytes = catalog
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err:?}")))?;

        for _ in 0..repeats {
            let again = run_async(catalog.publish(&backend, &from_id, &to_id, &plan_a))?
                .map_err(|err| TestCaseError::fail(format!("idempotent publish failed: {err:?}")))?;
            prop_assert_eq!(again, first);
            prop_assert_eq!(catalog.len(), 1);
            let encoded = catalog
                .encode()
                .map_err(|err| TestCaseError::fail(format!("encode failed: {err:?}")))?;
            prop_assert_eq!(encoded, baseline_bytes.clone());
        }

        let commits_before_refusals = backend.commit_count();

        let conflict_same_dir = run_async(catalog.publish(&backend, &from_id, &to_id, &plan_b))?;
        prop_assert_eq!(
            conflict_same_dir,
            Err(CatalogError::Graph(GraphError::Conflict))
        );

        let conflict_reverse = run_async(catalog.publish(&backend, &to_id, &from_id, &plan_a))?;
        prop_assert_eq!(
            conflict_reverse,
            Err(CatalogError::Graph(GraphError::Conflict))
        );

        let self_edge = run_async(catalog.publish(&backend, &from_id, &from_id, &plan_a))?;
        prop_assert_eq!(self_edge, Err(CatalogError::Graph(GraphError::SameSchema)));

        // Refused publishes must not commit any blobs to the backend.
        prop_assert_eq!(backend.commit_count(), commits_before_refusals);
        prop_assert_eq!(catalog.len(), 1);
    }

    #[test]
    fn prop_backend_commit_mismatch_and_partial_read_failure_atomicity(
        base_tag in 1u32..400,
        extra_pairs in 1usize..=4,
    ) {
        let backend = AuditBackend::default();
        let mut catalog = LensCatalog::new();

        for idx in 0..extra_pairs {
            let step_u32 = u32::try_from(idx)
                .map_err(|err| TestCaseError::fail(format!("u32 conversion failed: {err}")))?;
            let from_id = schema_id(base_tag + step_u32 * 2)?;
            let to_id = schema_id(base_tag + step_u32 * 2 + 1)?;
            let plan = simple_rename_plan("k_in", "k_out")?;
            run_async(catalog.publish(&backend, &from_id, &to_id, &plan))?
                .map_err(|err| TestCaseError::fail(format!("publish failed: {err:?}")))?;
        }

        let snapshot_bytes = catalog
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err:?}")))?;
        let snapshot_len = catalog.len();

        // Forge commit hash: publish must return BackendMismatch and leave catalog intact.
        backend.set_forge_commit_hash(true);
        let forged_from = schema_id(base_tag + 900)?;
        let forged_to = schema_id(base_tag + 901)?;
        let forged_plan = simple_rename_plan("f_in", "f_out")?;
        let mismatch = run_async(catalog.publish(&backend, &forged_from, &forged_to, &forged_plan))?;
        prop_assert_eq!(mismatch, Err(CatalogError::BackendMismatch));
        prop_assert_eq!(catalog.len(), snapshot_len);
        let after_mismatch = catalog
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err:?}")))?;
        prop_assert_eq!(after_mismatch, snapshot_bytes);

        // Inject a read failure on the last entry during load_graph.
        backend.set_forge_commit_hash(false);
        backend.set_fail_read_on_call(extra_pairs);
        let load_res = run_async(catalog.load_graph(&backend))?;
        prop_assert!(matches!(load_res, Err(CatalogError::Backend(_))));
    }

    #[test]
    fn prop_entries_lexicographic_order_and_decode_structural_rejections(
        raw_tags in prop::collection::vec(1u32..500, 2..=6),
    ) {
        let mut unique_tags: Vec<u32> = raw_tags;
        unique_tags.sort_unstable();
        unique_tags.dedup();
        prop_assume!(unique_tags.len() >= 3);

        let backend = AuditBackend::default();
        let mut catalog = LensCatalog::new();
        let pair_count = unique_tags.len() - 1;
        for idx in 0..pair_count {
            let from_id = schema_id(unique_tags[idx])?;
            let to_id = schema_id(unique_tags[idx + 1])?;
            let plan = simple_rename_plan("old_v", "new_v")?;
            run_async(catalog.publish(&backend, &from_id, &to_id, &plan))?
                .map_err(|err| TestCaseError::fail(format!("publish failed: {err:?}")))?;
        }

        let ordered: Vec<(Vec<u8>, Vec<u8>)> = catalog.entries().map(key_bytes).collect();
        for window in ordered.windows(2) {
            prop_assert!(window[0] < window[1]);
        }

        let encoded = catalog
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err:?}")))?;
        let decoded_val = decode_canonical(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode_canonical failed: {err:?}")))?;
        let Value::Array(top) = decoded_val else {
            return Err(TestCaseError::fail("encoded catalog must be CBOR array"));
        };
        let [Value::UInt(ver), Value::Array(items)] = top.as_slice() else {
            return Err(TestCaseError::fail("unexpected catalog top-level shape"));
        };
        prop_assert_eq!(*ver, CATALOG_VERSION);
        prop_assert_eq!(items.len(), pair_count);

        // 1. Swapping first two entries violates canonical order.
        let mut swapped = items.clone();
        swapped.swap(0, 1);
        let swapped_bytes = encode_canonical(&Value::Array(vec![
            Value::UInt(CATALOG_VERSION),
            Value::Array(swapped),
        ]))
        .map_err(|err| TestCaseError::fail(format!("encode_canonical failed: {err:?}")))?;
        prop_assert_eq!(
            LensCatalog::decode(&swapped_bytes),
            Err(CatalogError::Malformed("not canonical"))
        );

        // 2. Duplicating the first entry yields GraphError::Conflict.
        let mut duped = items.clone();
        duped.push(items[0].clone());
        let duped_bytes = encode_canonical(&Value::Array(vec![
            Value::UInt(CATALOG_VERSION),
            Value::Array(duped),
        ]))
        .map_err(|err| TestCaseError::fail(format!("encode_canonical failed: {err:?}")))?;
        prop_assert_eq!(
            LensCatalog::decode(&duped_bytes),
            Err(CatalogError::Graph(GraphError::Conflict))
        );

        // 3. Truncating an entry to 3 fields yields Malformed("entry").
        if let Value::Array(first_fields) = &items[0] {
            let short_entry = Value::Array(first_fields[..3].to_vec());
            let bad_arity_bytes = encode_canonical(&Value::Array(vec![
                Value::UInt(CATALOG_VERSION),
                Value::Array(vec![short_entry]),
            ]))
            .map_err(|err| TestCaseError::fail(format!("encode_canonical failed: {err:?}")))?;
            prop_assert_eq!(
                LensCatalog::decode(&bad_arity_bytes),
                Err(CatalogError::Malformed("entry"))
            );
        }
    }

    #[test]
    fn prop_decode_rejects_bad_schema_ids_bad_digests_and_fuzz_bytes(
        bad_id in prop::collection::vec(any::<u8>(), 0..=8),
        bad_digest_len in (0usize..=64).prop_filter("must not be 32", |len| *len != 32),
        fuzz_bytes in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let valid_from = Id::Content(schema_id(10)?).to_bytes();
        let valid_to = Id::Content(schema_id(20)?).to_bytes();
        let good_digest = vec![0x42u8; 32];

        // Bad schema ID bytes in `from`.
        let bad_id_cbor = encode_canonical(&Value::Array(vec![
            Value::UInt(CATALOG_VERSION),
            Value::Array(vec![Value::Array(vec![
                Value::Bytes(bad_id),
                Value::Bytes(valid_to.clone()),
                Value::Bytes(good_digest.clone()),
                Value::Bytes(good_digest.clone()),
            ])]),
        ]))
        .map_err(|err| TestCaseError::fail(format!("encode_canonical failed: {err:?}")))?;
        prop_assert_eq!(
            LensCatalog::decode(&bad_id_cbor),
            Err(CatalogError::Malformed("schema id"))
        );

        // Non-32-byte digest in `blob`.
        let bad_digest_cbor = encode_canonical(&Value::Array(vec![
            Value::UInt(CATALOG_VERSION),
            Value::Array(vec![Value::Array(vec![
                Value::Bytes(valid_from),
                Value::Bytes(valid_to),
                Value::Bytes(good_digest),
                Value::Bytes(vec![0x11u8; bad_digest_len]),
            ])]),
        ]))
        .map_err(|err| TestCaseError::fail(format!("encode_canonical failed: {err:?}")))?;
        prop_assert_eq!(
            LensCatalog::decode(&bad_digest_cbor),
            Err(CatalogError::Malformed("digest"))
        );

        // Arbitrary fuzz input must never panic; if it decodes, re-encoding must match verbatim.
        if let Ok(decoded) = LensCatalog::decode(&fuzz_bytes) {
            let reencoded = decoded
                .encode()
                .map_err(|err| TestCaseError::fail(format!("re-encode failed: {err:?}")))?;
            prop_assert_eq!(reencoded, fuzz_bytes);
        }
    }
}
