//! Property-based audit tests for `id_store::collab_graph::author`
//! (`Batch`, `Session`, `SignedBatch`, `DocumentLog::{sign, accept, batch_range, batches}`).

use ed25519_dalek::SigningKey;
use id_store::collab_graph::{Descriptor, DocumentLog, Session, SignedBatch};
use proptest::prelude::*;
use serde_json::{Value, json};
use tempfile::tempdir;

fn proptest_cfg(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

fn hex64(seed: [u8; 32]) -> String {
    hex::encode(seed)
}

fn graph_id(seed: [u8; 32]) -> String {
    format!("content/raw-blake3-256.{}", hex::encode(seed))
}

fn encode_steps_frame(base: u64, steps: &[Value], client: u64) -> Result<Vec<u8>, String> {
    let payload = (1_u64, base, steps, client);
    rmp_serde::to_vec(&payload).map_err(|err| format!("msgpack encode failed: {err}"))
}

fn make_descriptor(
    origin_bytes: [u8; 32],
    owner_bytes: [u8; 32],
    build_bytes: [u8; 32],
    mode_idx: u8,
    class_idx: u8,
) -> Result<Descriptor, String> {
    let mode = match mode_idx % 4 {
        0 => "rich",
        1 => "markdown",
        2 => "plain",
        _ => "raw",
    };
    let classification = match class_idx % 3 {
        0 => "public",
        1 => "internal",
        _ => "private",
    };
    Descriptor::new(
        &hex64(origin_bytes),
        "namespace",
        &graph_id(owner_bytes),
        mode,
        &graph_id(build_bytes),
        classification,
    )
    .map_err(|err| format!("descriptor construction failed: {err}"))
}

fn sample_pm_doc(text: &str) -> Value {
    json!({
        "type": "doc",
        "content": [
            {
                "type": "paragraph",
                "content": [
                    { "type": "text", "text": text }
                ]
            }
        ]
    })
}

fn sample_steps(count: usize, tag: u32) -> Vec<Value> {
    (0..count)
        .map(|idx| {
            json!({
                "stepType": "replace",
                "from": idx,
                "to": idx,
                "tag": tag
            })
        })
        .collect()
}

proptest! {
    #![proptest_config(proptest_cfg(24))]

    #[test]
    fn prop_sign_accept_decode_and_batches_roundtrip(
        key_bytes in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        host_bytes in any::<[u8; 32]>(),
        auth_bytes in any::<[u8; 32]>(),
        mode_idx in any::<u8>(),
        class_idx in any::<u8>(),
        step_count in 1_usize..=4,
        client_id in 1_u64..100_000,
        tag in any::<u32>(),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("collab.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let desc = make_descriptor(origin_bytes, owner_bytes, build_bytes, mode_idx, class_idx)
            .map_err(TestCaseError::fail)?;
        let doc_id = desc.id().map_err(|err| TestCaseError::fail(format!("doc id: {err}")))?;
        let snap = log
            .create(&desc, &sample_pm_doc("initial"))
            .map_err(|err| TestCaseError::fail(format!("create: {err}")))?;

        let session = Session {
            doc: doc_id,
            session: format!("sess-{tag}"),
            host: hex64(host_bytes),
            initial_head: snap.head,
            initial_version: 0,
        };
        let signer = SigningKey::from_bytes(&key_bytes);
        let authority = graph_id(auth_bytes);
        let steps = sample_steps(step_count, tag);
        let frame = encode_steps_frame(0, &steps, client_id).map_err(TestCaseError::fail)?;

        let signed = log
            .sign(&session, &signer, &authority, &frame)
            .map_err(|err| TestCaseError::fail(format!("sign: {err}")))?;

        let (verified_session, header_batch) = SignedBatch::verify_header(&signed.header)
            .map_err(|err| TestCaseError::fail(format!("verify_header: {err}")))?;
        prop_assert_eq!(&verified_session, &session);

        let (decoded_batch, decoded_steps, decoded_client) = signed
            .decode()
            .map_err(|err| TestCaseError::fail(format!("decode: {err}")))?;
        prop_assert_eq!(&decoded_batch, &header_batch);
        prop_assert_eq!(&decoded_steps, &steps);
        prop_assert_eq!(decoded_client, client_id);
        prop_assert_eq!(decoded_batch.sequence, 0);
        prop_assert_eq!(decoded_batch.base_version, 0);
        prop_assert_eq!(decoded_batch.steps, u64::try_from(step_count).unwrap_or(0));

        let accepted = log
            .accept(&session, &signed, |_| true, |_| Ok(()))
            .map_err(|err| TestCaseError::fail(format!("accept: {err}")))?;
        prop_assert_eq!(&accepted, &decoded_batch);

        // Idempotent redelivery of the exact same signed batch succeeds with identical metadata.
        let redelivered = log
            .accept(&session, &signed, |_| true, |_| Ok(()))
            .map_err(|err| TestCaseError::fail(format!("redeliver: {err}")))?;
        prop_assert_eq!(&redelivered, &accepted);

        let all = log
            .batches(&session, "sensitive")
            .map_err(|err| TestCaseError::fail(format!("batches: {err}")))?;
        prop_assert_eq!(all.len(), 1);
        prop_assert_eq!(&all[0].0, &accepted);
        prop_assert_eq!(&all[0].1, &signed);

        let tip = accepted.through();
        prop_assert_eq!(&tip.session, &session.session);
        prop_assert_eq!(tip.sequence, 0);
        prop_assert_eq!(tip.version, u64::try_from(step_count).unwrap_or(0));

        let ranged = log
            .batch_range(&session, "sensitive", None, Some(&tip), 32, |_| true)
            .map_err(|err| TestCaseError::fail(format!("batch_range: {err}")))?;
        prop_assert_eq!(ranged.len(), 1);
        prop_assert_eq!(&ranged[0].0, &accepted);
    }

    #[test]
    fn prop_signed_batch_tampered_frame_or_header_fails_closed(
        key_bytes in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        host_bytes in any::<[u8; 32]>(),
        auth_bytes in any::<[u8; 32]>(),
        flip_idx in any::<usize>(),
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("tamper.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let desc = make_descriptor(origin_bytes, owner_bytes, build_bytes, 0, 0)
            .map_err(TestCaseError::fail)?;
        let doc_id = desc.id().map_err(|err| TestCaseError::fail(format!("doc id: {err}")))?;
        let snap = log
            .create(&desc, &sample_pm_doc("tamper-check"))
            .map_err(|err| TestCaseError::fail(format!("create: {err}")))?;

        let session = Session {
            doc: doc_id,
            session: "sess-tamper".to_owned(),
            host: hex64(host_bytes),
            initial_head: snap.head,
            initial_version: 0,
        };
        let signer = SigningKey::from_bytes(&key_bytes);
        let frame = encode_steps_frame(0, &sample_steps(1, 7), 42).map_err(TestCaseError::fail)?;
        let signed = log
            .sign(&session, &signer, &graph_id(auth_bytes), &frame)
            .map_err(|err| TestCaseError::fail(format!("sign: {err}")))?;

        let mut bad_frame = signed.clone();
        if !bad_frame.frame.is_empty() {
            let pos = flip_idx % bad_frame.frame.len();
            bad_frame.frame[pos] ^= flip_mask;
            prop_assert!(bad_frame.decode().is_err());
        }

        let mut bad_header = signed;
        if !bad_header.header.is_empty() {
            let pos = flip_idx % bad_header.header.len();
            bad_header.header[pos] ^= flip_mask;
            prop_assert!(SignedBatch::verify_header(&bad_header.header).is_err());
            prop_assert!(bad_header.decode().is_err());
        }
    }

    #[test]
    fn prop_accept_rejects_unauthorized_or_invalid_without_mutating_log(
        key_bytes in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        host_bytes in any::<[u8; 32]>(),
        auth_bytes in any::<[u8; 32]>(),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("reject.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let desc = make_descriptor(origin_bytes, owner_bytes, build_bytes, 1, 1)
            .map_err(TestCaseError::fail)?;
        let doc_id = desc.id().map_err(|err| TestCaseError::fail(format!("doc id: {err}")))?;
        let snap = log
            .create(&desc, &sample_pm_doc("reject-check"))
            .map_err(|err| TestCaseError::fail(format!("create: {err}")))?;

        let session = Session {
            doc: doc_id,
            session: "sess-reject".to_owned(),
            host: hex64(host_bytes),
            initial_head: snap.head,
            initial_version: 0,
        };
        let signer = SigningKey::from_bytes(&key_bytes);
        let frame = encode_steps_frame(0, &sample_steps(1, 9), 99).map_err(TestCaseError::fail)?;
        let signed = log
            .sign(&session, &signer, &graph_id(auth_bytes), &frame)
            .map_err(|err| TestCaseError::fail(format!("sign: {err}")))?;

        prop_assert!(log.accept(&session, &signed, |_| false, |_| Ok(())).is_err());
        prop_assert!(
            log.accept(&session, &signed, |_| true, |_| Err(anyhow::anyhow!("invalid step")))
                .is_err()
        );

        let mut other_session = session.clone();
        other_session.session = "sess-other".to_owned();
        prop_assert!(log.accept(&other_session, &signed, |_| true, |_| Ok(())).is_err());

        let all = log
            .batches(&session, "sensitive")
            .map_err(|err| TestCaseError::fail(format!("batches: {err}")))?;
        prop_assert!(all.is_empty());
    }

    #[test]
    fn prop_batch_range_rejects_oversize_limit(
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        host_bytes in any::<[u8; 32]>(),
        limit in 33_usize..=512,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("limit.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let desc = make_descriptor(origin_bytes, owner_bytes, build_bytes, 2, 0)
            .map_err(TestCaseError::fail)?;
        let doc_id = desc.id().map_err(|err| TestCaseError::fail(format!("doc id: {err}")))?;
        let snap = log
            .create(&desc, &sample_pm_doc("limit-check"))
            .map_err(|err| TestCaseError::fail(format!("create: {err}")))?;

        let session = Session {
            doc: doc_id,
            session: "sess-limit".to_owned(),
            host: hex64(host_bytes),
            initial_head: snap.head,
            initial_version: 0,
        };
        prop_assert!(log.batch_range(&session, "sensitive", None, None, limit, |_| true).is_err());
    }

    #[test]
    fn prop_verify_header_arbitrary_bytes_never_panics(
        raw in proptest::collection::vec(any::<u8>(), 0..=256),
    ) {
        prop_assert!(SignedBatch::verify_header(&raw).is_err());
    }
}
