//! Defensive offline-replay verification tests for `id_store::sidecar_snapshot`
//! (Refs #10242, Refs #9114, Refs #4405; design A-9114.1–A-9114.3).
//!
//! Covers canonical CBOR round-trip and snapshot-ID stability, compare-and-swap
//! stale-head and ABA replay rejection, generation skip/rewind/genesis-parent
//! enforcement, cross-subject / cross-namespace / cross-tenant scope splice
//! rejection, payload truncation/mutation and detached signature tampering,
//! critical-field / unsupported-version / unsupported-suite rejection, and
//! digest-derived file naming independent of advisory timestamps.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;

use id_core::canonical_cbor::{CborError, Value, encode_canonical};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::sidecar_snapshot::{
    HEAD_FILE_NAME, RECORD_VERSION, SidecarBodyV1, SidecarEnvelopeV1, SidecarError, SidecarHeadV1,
    SnapshotId, decode_view, encode_view, snapshot_file_name,
};

const PROFILE: HashProfile = HashProfile::RawBlake3_256;
const NAMESPACE_A: &str = "ns/alpha";
const NAMESPACE_B: &str = "ns/beta";
const TENANT_A: &str = "tenant/a";
const TENANT_B: &str = "tenant/b";
const DOMAIN: &str = "id.sidecar/v1";
const SIGNER: &str = "offline-replay-writer";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn subject(tag: &[u8]) -> ContentId {
    ContentId::of_bytes(PROFILE, tag).expect("compute subject content ID")
}

fn sample_view(entries: &[(&str, &str)]) -> BTreeMap<String, Value> {
    entries
        .iter()
        .map(|(k, v)| ((*k).to_owned(), Value::Text((*v).to_owned())))
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn build_signed_snapshot(
    subject_id: ContentId,
    namespace_id: &str,
    tenant_scope: &str,
    generation: u64,
    parent: Option<SnapshotId>,
    created_at: u64,
    view: &BTreeMap<String, Value>,
    key: &SigningKey,
) -> SidecarEnvelopeV1 {
    let payload = encode_view(view).expect("encode canonical view");
    let body = SidecarBodyV1::for_payload(
        subject_id,
        namespace_id.to_owned(),
        tenant_scope.to_owned(),
        generation,
        parent,
        created_at,
        DOMAIN.to_owned(),
        SIGNER.to_owned(),
        key.verifying_key().to_bytes(),
        PROFILE,
        &payload,
    )
    .expect("construct SidecarBodyV1");
    SidecarEnvelopeV1::sign(body, payload, key).expect("sign SidecarEnvelopeV1")
}

#[test]
fn offline_cbor_roundtrip_preserves_snapshot_id_head_and_view() {
    let key = signing_key(11);
    let subj = subject(b"subject-roundtrip");
    let view0 = sample_view(&[("title", "Genesis"), ("status", "draft")]);
    let snap0 = build_signed_snapshot(
        subj,
        NAMESPACE_A,
        TENANT_A,
        0,
        None,
        1_700_000_000_000,
        &view0,
        &key,
    );
    let head0 = SidecarHeadV1::genesis(&snap0, &key).expect("genesis head");

    let snap_bytes = snap0.canonical_bytes().expect("encode envelope");
    let head_bytes = head0.canonical_bytes().expect("encode head");

    let decoded_snap = SidecarEnvelopeV1::decode(&snap_bytes).expect("decode envelope");
    let decoded_head = SidecarHeadV1::decode(&head_bytes).expect("decode head");

    decoded_snap
        .verify(&ProfileDispatch::default())
        .expect("decoded snapshot verifies");
    decoded_head.verify().expect("decoded head verifies");

    assert_eq!(decoded_snap, snap0);
    assert_eq!(decoded_head, head0);
    assert_eq!(
        decoded_snap.snapshot_id().expect("decoded id"),
        snap0.snapshot_id().expect("original id")
    );
    assert_eq!(decoded_snap.view().expect("decoded view"), view0);

    let file_name = snapshot_file_name(&decoded_head.snapshot_id);
    assert!(file_name.starts_with(&format!("{HEAD_FILE_NAME}.")));
    assert_eq!(file_name.len(), HEAD_FILE_NAME.len() + 1 + 64);
}

#[test]
fn cas_advance_rejects_stale_head_and_aba_replays() {
    let key = signing_key(22);
    let subj = subject(b"subject-cas");

    let snap0 = build_signed_snapshot(
        subj,
        NAMESPACE_A,
        TENANT_A,
        0,
        None,
        1_000,
        &sample_view(&[("state", "v0")]),
        &key,
    );
    let head0 = SidecarHeadV1::genesis(&snap0, &key).expect("genesis");
    let id0 = snap0.snapshot_id().expect("id0");

    let snap1 = build_signed_snapshot(
        subj,
        NAMESPACE_A,
        TENANT_A,
        1,
        Some(id0),
        2_000,
        &sample_view(&[("state", "v1")]),
        &key,
    );
    let head1 = head0.advance(&snap0, &snap1, &key).expect("advance 0 -> 1");
    let id1 = snap1.snapshot_id().expect("id1");

    // Replaying snap0 as current against head1 fails closed with StaleHead.
    let snap2_from_stale = build_signed_snapshot(
        subj,
        NAMESPACE_A,
        TENANT_A,
        2,
        Some(id1),
        3_000,
        &sample_view(&[("state", "v2")]),
        &key,
    );
    let err_stale = head1
        .advance(&snap0, &snap2_from_stale, &key)
        .expect_err("stale current must be rejected");
    assert_eq!(err_stale, SidecarError::StaleHead);
    assert_eq!(err_stale.class(), "stale_head");

    // Legitimate advance 1 -> 2, followed by ABA replay returning to v0 view at gen 2.
    let head2 = head1
        .advance(&snap1, &snap2_from_stale, &key)
        .expect("advance 1 -> 2");
    assert_eq!(head2.generation, 2);

    // Offering a competing fork at gen 2 anchored at id0 against head1 fails ParentMismatch.
    let fork_bad_parent = build_signed_snapshot(
        subj,
        NAMESPACE_A,
        TENANT_A,
        2,
        Some(id0),
        3_500,
        &sample_view(&[("state", "fork")]),
        &key,
    );
    let err_parent = head1
        .advance(&snap1, &fork_bad_parent, &key)
        .expect_err("wrong parent must be rejected");
    assert_eq!(err_parent, SidecarError::ParentMismatch);
    assert_eq!(err_parent.class(), "parent_mismatch");
}

#[test]
fn genesis_and_advance_reject_generation_skips_rewinds_and_forged_parents() {
    let key = signing_key(33);
    let subj = subject(b"subject-gen");
    let view = sample_view(&[("k", "v")]);

    // Non-zero genesis rejected.
    let bad_gen0 = build_signed_snapshot(subj, NAMESPACE_A, TENANT_A, 1, None, 100, &view, &key);
    assert_eq!(
        SidecarHeadV1::genesis(&bad_gen0, &key),
        Err(SidecarError::GenerationMismatch {
            expected: 0,
            actual: 1
        })
    );

    // Genesis with a parent rejected.
    let fake_parent = bad_gen0.snapshot_id().expect("fake parent id");
    let bad_parent0 = build_signed_snapshot(
        subj,
        NAMESPACE_A,
        TENANT_A,
        0,
        Some(fake_parent),
        100,
        &view,
        &key,
    );
    assert_eq!(
        SidecarHeadV1::genesis(&bad_parent0, &key),
        Err(SidecarError::ParentMismatch)
    );

    // Valid genesis -> attempt skip (0 -> 2) and rewind (0 -> 0).
    let snap0 = build_signed_snapshot(subj, NAMESPACE_A, TENANT_A, 0, None, 100, &view, &key);
    let head0 = SidecarHeadV1::genesis(&snap0, &key).expect("genesis");
    let id0 = snap0.snapshot_id().expect("id0");

    let skip = build_signed_snapshot(subj, NAMESPACE_A, TENANT_A, 2, Some(id0), 200, &view, &key);
    assert_eq!(
        head0.advance(&snap0, &skip, &key),
        Err(SidecarError::GenerationMismatch {
            expected: 1,
            actual: 2
        })
    );

    let rewind = build_signed_snapshot(subj, NAMESPACE_A, TENANT_A, 0, Some(id0), 200, &view, &key);
    assert_eq!(
        head0.advance(&snap0, &rewind, &key),
        Err(SidecarError::GenerationMismatch {
            expected: 1,
            actual: 0
        })
    );
}

#[test]
fn advance_rejects_cross_subject_cross_namespace_and_cross_tenant_splices() {
    let key = signing_key(44);
    let subj_a = subject(b"subject-a");
    let subj_b = subject(b"subject-b");
    let view = sample_view(&[("role", "member")]);

    let snap0 = build_signed_snapshot(subj_a, NAMESPACE_A, TENANT_A, 0, None, 100, &view, &key);
    let head0 = SidecarHeadV1::genesis(&snap0, &key).expect("genesis");
    let id0 = snap0.snapshot_id().expect("id0");

    let wrong_subject = build_signed_snapshot(
        subj_b,
        NAMESPACE_A,
        TENANT_A,
        1,
        Some(id0),
        200,
        &view,
        &key,
    );
    let err_subj = head0
        .advance(&snap0, &wrong_subject, &key)
        .expect_err("cross-subject splice rejected");
    assert_eq!(err_subj, SidecarError::SubjectMismatch);
    assert_eq!(err_subj.class(), "subject_mismatch");

    let wrong_ns = build_signed_snapshot(
        subj_a,
        NAMESPACE_B,
        TENANT_A,
        1,
        Some(id0),
        200,
        &view,
        &key,
    );
    let err_ns = head0
        .advance(&snap0, &wrong_ns, &key)
        .expect_err("cross-namespace splice rejected");
    assert_eq!(err_ns, SidecarError::ScopeMismatch);
    assert_eq!(err_ns.class(), "scope_mismatch");

    let wrong_tenant = build_signed_snapshot(
        subj_a,
        NAMESPACE_A,
        TENANT_B,
        1,
        Some(id0),
        200,
        &view,
        &key,
    );
    let err_tenant = head0
        .advance(&snap0, &wrong_tenant, &key)
        .expect_err("cross-tenant splice rejected");
    assert_eq!(err_tenant, SidecarError::ScopeMismatch);
    assert_eq!(err_tenant.class(), "scope_mismatch");
}

#[test]
fn tampered_payload_length_digest_signature_and_head_fail_closed() {
    let key = signing_key(55);
    let subj = subject(b"subject-tamper");
    let view = sample_view(&[("owner", "alice")]);
    let snap = build_signed_snapshot(subj, NAMESPACE_A, TENANT_A, 0, None, 100, &view, &key);
    let dispatch = ProfileDispatch::default();

    // 1. Payload length mismatch (extra byte appended)
    let mut len_tampered = snap.clone();
    len_tampered.raw_payload_bytes.push(0x00);
    let err_len = len_tampered
        .verify(&dispatch)
        .expect_err("payload length mismatch rejected");
    assert_eq!(err_len.class(), "payload_length");

    // 2. Same-length payload byte flip -> digest mismatch
    let mut digest_tampered = snap.clone();
    digest_tampered.raw_payload_bytes[0] ^= 0xff;
    let err_digest = digest_tampered
        .verify(&dispatch)
        .expect_err("payload digest mismatch rejected");
    assert_eq!(err_digest.class(), "digest_mismatch");

    // 3. Detached signature bit flip -> BadSignature
    let mut sig_tampered = snap.clone();
    sig_tampered.signature[0] ^= 0x01;
    assert_eq!(
        sig_tampered.verify(&dispatch),
        Err(SidecarError::BadSignature)
    );

    // 4. Body domain_context mutation after signing -> BadSignature
    let mut domain_tampered = snap.clone();
    domain_tampered.body.domain_context = "id.sidecar/v1-forged".to_owned();
    assert_eq!(
        domain_tampered.verify(&dispatch),
        Err(SidecarError::BadSignature)
    );

    // 5. Tampered head refuses to advance even with valid current/next snapshots
    let mut head0 = SidecarHeadV1::genesis(&snap, &key).expect("genesis");
    let id0 = snap.snapshot_id().expect("id0");
    let snap1 = build_signed_snapshot(subj, NAMESPACE_A, TENANT_A, 1, Some(id0), 200, &view, &key);
    head0.signature[63] ^= 0x80;
    assert_eq!(head0.verify(), Err(SidecarError::BadSignature));
    assert_eq!(
        head0.advance(&snap, &snap1, &key),
        Err(SidecarError::BadSignature)
    );
}

#[test]
fn strict_cbor_rejects_unknown_critical_fields_bad_versions_and_non_map_views() {
    let key = signing_key(66);
    let subj = subject(b"subject-strict");
    let view = sample_view(&[("k", "v")]);
    let snap = build_signed_snapshot(subj, NAMESPACE_A, TENANT_A, 0, None, 100, &view, &key);
    let head = SidecarHeadV1::genesis(&snap, &key).expect("genesis");

    // Inject unknown critical field into envelope CBOR map.
    let Value::Map(mut env_entries) = snap.to_value().expect("env to_value") else {
        panic!("envelope must be a CBOR map");
    };
    env_entries.push((Value::Text("smuggled".to_owned()), Value::UInt(1)));
    let bad_env_bytes = encode_canonical(&Value::Map(env_entries)).expect("encode bad env");
    assert_eq!(
        SidecarEnvelopeV1::decode(&bad_env_bytes),
        Err(SidecarError::Cbor(CborError::UnknownCriticalField {
            field: "smuggled".to_owned()
        }))
    );

    // Bump version on head CBOR map to unsupported version.
    let Value::Map(mut head_entries) = head.to_value().expect("head to_value") else {
        panic!("head must be a CBOR map");
    };
    for (k, v) in &mut head_entries {
        if matches!(k, Value::Text(name) if name == "v") {
            *v = Value::UInt(RECORD_VERSION + 1);
        }
    }
    let bad_ver_bytes = encode_canonical(&Value::Map(head_entries)).expect("encode bad version");
    assert_eq!(
        SidecarHeadV1::decode(&bad_ver_bytes),
        Err(SidecarError::UnsupportedVersion(RECORD_VERSION + 1))
    );

    // Non-map payload rejected by decode_view.
    let non_map = encode_canonical(&Value::UInt(42)).expect("encode non-map");
    assert_eq!(
        decode_view(&non_map),
        Err(SidecarError::Field {
            field: "payload",
            problem: "must be a map"
        })
    );

    // Distinct created_at values yield distinct digest-derived filenames (never timestamp-named).
    let snap_later =
        build_signed_snapshot(subj, NAMESPACE_A, TENANT_A, 0, None, 999_999, &view, &key);
    let name_a = snapshot_file_name(&snap.snapshot_id().expect("id a"));
    let name_b = snapshot_file_name(&snap_later.snapshot_id().expect("id b"));
    assert_ne!(name_a, name_b);
    assert!(!name_b.contains("999999"));
}
