//! Deterministic execution and cryptographic verification of signed
//! [`BlobMigrationPlan`]s emitting `id/succeeds` lineage (`IDEA-0654`, `IDEA-0450`).
//!
//! ABI drift audit (`2026-12-26T05:05:17Z`): pure Rust blob-migration execution and
//! verification module with no C FFI exports or Roc host shims; verified free of drift
//! against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`.

use std::collections::BTreeSet;
use std::fmt;

use ed25519_dalek::SigningKey;
use zeroize::Zeroizing;

use crate::content_id::raw_content_id;
use crate::hash_profile::ProfileDispatch;
use crate::id_shape::HashProfile;
use crate::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

use super::super::blob_object::{
    BLOB_OBJECT_DOMAIN, BlobLineageEdge, BlobLineageGraph, BlobLineageKind, BlobObjectV1,
    OpenedBlobObject, open_blob_object,
};
use super::codec::check_bounded_label;
use super::crypto::{BlobSealContext, open_blob_payload, reencrypt_blob_payload};
use super::key_material::BlobKeyMaterial;
use super::policy::{ResidencyRelation, ResidencyWaiver};
use super::records::{BlobMigrationPlan, BlobMigrationReceipt, BlobMigrationReceiptPayload};
use super::{
    BLOB_MIGRATION_WIRE_VERSION, BlobMigrationError, MAX_REASON_BYTES,
    MIGRATION_TARGET_CONTEXT_PREFIX, WaiverId, verify_migration_public_key,
};

/// Authorization policy context supplied when executing or verifying a migration.
#[derive(Clone, Debug)]
pub struct BlobMigrationPolicyContext<'a> {
    /// Authorized Ed25519 policy-issuer public keys allowed to sign
    /// [`ResidencyWaiver`] records. An empty set always fails closed for any
    /// widening or incomparable residency shift.
    pub authorized_policy_issuers: &'a BTreeSet<[u8; 32]>,
    /// Minimum accepted [`super::ResidencyWaiverPayload::policy_epoch`].
    pub min_policy_epoch: u64,
}

/// Source and target symmetric key materials used during migration execution or verification.
#[derive(Clone, Debug)]
pub struct BlobMigrationKeyPair<'a> {
    /// Key material required to open the source payload.
    pub source_key: &'a BlobKeyMaterial,
    /// Key material used to seal the target payload.
    pub target_key: &'a BlobKeyMaterial,
}

/// Executor identity and Ed25519 signing key used to sign the migrated target
/// envelope and [`BlobMigrationReceipt`].
pub struct BlobMigrationExecutor<'a> {
    /// Signer label recorded in the target `id.blob/v1` envelope (`1..=256` bytes).
    pub signer_id: &'a str,
    /// Executor Ed25519 signing key.
    pub signing_key: &'a SigningKey,
}

impl fmt::Debug for BlobMigrationExecutor<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BlobMigrationExecutor")
            .field("signer_id", &self.signer_id)
            .field("signing_key", &"<redacted>")
            .finish()
    }
}

/// Borrowed migration artifacts verified by [`verify_blob_migration_with_payloads`].
#[derive(Clone, Debug)]
pub struct BlobMigrationArtifacts<'a> {
    /// Source `id.blob/v1` opened object.
    pub source: &'a OpenedBlobObject,
    /// Migrated target `id.blob/v1` opened object.
    pub target: &'a OpenedBlobObject,
    /// `id/succeeds` lineage edge linking `source -> target`.
    pub succeeds_edge: &'a BlobLineageEdge,
    /// Signed [`BlobMigrationReceipt`].
    pub receipt: &'a BlobMigrationReceipt,
}

/// Source and target raw payload byte slices for full decryption verification.
#[derive(Clone, Copy, Debug)]
pub struct BlobMigrationPayloads<'a> {
    /// Source payload bytes matching `source.blob.content_id`.
    pub source_payload_bytes: &'a [u8],
    /// Target payload bytes matching `target.blob.content_id`.
    pub target_payload_bytes: &'a [u8],
}

/// Complete deterministic output of [`execute_blob_migration`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlobMigrationOutcome {
    /// Newly signed target `id.blob/v1` [`OpenedBlobObject`] committing
    /// `body.predecessor = Some(source.id)`.
    pub target_object: OpenedBlobObject,
    /// Target payload bytes (plaintext or `IDBM` v1 sealed AEAD ciphertext).
    pub target_payload_bytes: Vec<u8>,
    /// Cryptographically verified `id/succeeds` edge (`source.id -> target.id`).
    pub succeeds_edge: BlobLineageEdge,
    /// Signed [`BlobMigrationReceipt`] committing all migration outputs.
    pub receipt: BlobMigrationReceipt,
}

fn verify_source_matches_plan(
    plan: &BlobMigrationPlan,
    source: &OpenedBlobObject,
) -> Result<OpenedBlobObject, BlobMigrationError> {
    let verified = open_blob_object(source.envelope.clone(), &ProfileDispatch::default())?;
    let checks: [(bool, &str); 7] = [
        (
            verified.id == source.id,
            "source envelope ID does not match verified digest",
        ),
        (
            verified.blob == source.blob,
            "source OpenedBlobObject.blob does not match verified envelope payload",
        ),
        (
            verified.id == plan.payload.source_object_id,
            "source_object_id does not match plan",
        ),
        (
            verified.blob.logical_id == plan.payload.logical_id,
            "source logical_id does not match plan",
        ),
        (
            verified.blob.content_id == plan.payload.source_content_id,
            "source content_id does not match plan",
        ),
        (
            verified.blob.encryption == plan.payload.source_encryption,
            "source encryption profile does not match plan",
        ),
        (
            verified.blob.residency_scope == plan.payload.source_residency,
            "source residency_scope does not match plan",
        ),
    ];
    for (ok, detail) in checks {
        if !ok {
            return Err(BlobMigrationError::SourceObjectMismatch {
                detail: detail.to_owned(),
            });
        }
    }
    plan.payload.source_tier.validate_for_blob(&verified.blob)?;
    Ok(verified)
}

fn verify_waiver_requirement(
    plan: &BlobMigrationPlan,
    relation: ResidencyRelation,
    waiver: Option<&ResidencyWaiver>,
    policy_ctx: &BlobMigrationPolicyContext<'_>,
) -> Result<Option<WaiverId>, BlobMigrationError> {
    match waiver {
        Some(w) => {
            // Even on Equal / StrictlyTighter plans, a supplied waiver is still
            // strictly verified so forged or mismatched waivers never slip past.
            let wid = w.verify_for_plan(
                plan,
                policy_ctx.authorized_policy_issuers,
                policy_ctx.min_policy_epoch,
            )?;
            Ok(Some(wid))
        }
        None if relation.requires_waiver() => {
            Err(BlobMigrationError::ResidencyWideningRequiresWaiver { relation })
        }
        None => Ok(None),
    }
}

fn verify_lineage_in_graph(
    source: &OpenedBlobObject,
    target: &OpenedBlobObject,
    edge: &BlobLineageEdge,
) -> Result<[u8; 32], BlobMigrationError> {
    if edge.kind != BlobLineageKind::Succeeds
        || edge.from != source.id
        || edge.to != target.id
        || source.id == target.id
    {
        return Err(BlobMigrationError::LineageVerificationFailed {
            detail: "succeeds edge must link distinct source.id -> target.id".to_owned(),
        });
    }
    let mut graph = BlobLineageGraph::new();
    graph.register(source)?;
    graph.register(target)?;
    graph.add_edge(edge.clone())?;

    if graph.heads(source.blob.logical_id) != vec![target.id] {
        return Err(BlobMigrationError::LineageVerificationFailed {
            detail: "migrated target did not become the sole head in lineage graph".to_owned(),
        });
    }
    if graph.ancestors(&target.id) != vec![source.id] {
        return Err(BlobMigrationError::LineageVerificationFailed {
            detail: "source object is not the immediate ancestor of target".to_owned(),
        });
    }
    let edge_cbor = edge.to_cbor_bytes()?;
    Ok(*blake3::hash(&edge_cbor).as_bytes())
}

const fn ensure_receipt_field(ok: bool, field: &'static str) -> Result<(), BlobMigrationError> {
    if ok {
        Ok(())
    } else {
        Err(BlobMigrationError::ReceiptMismatch { field })
    }
}

/// Deterministically execute a signed [`BlobMigrationPlan`].
///
/// Re-encrypts or re-seals the payload, signs the target `id.blob/v1` envelope
/// with `body.predecessor = Some(source.id)`, validates the `id/succeeds` edge
/// via [`BlobLineageGraph`], and signs a [`BlobMigrationReceipt`].
pub fn execute_blob_migration(
    plan: &BlobMigrationPlan,
    waiver: Option<&ResidencyWaiver>,
    policy_ctx: &BlobMigrationPolicyContext<'_>,
    source: &OpenedBlobObject,
    source_payload_bytes: &[u8],
    keys: &BlobMigrationKeyPair<'_>,
    executor: &BlobMigrationExecutor<'_>,
) -> Result<BlobMigrationOutcome, BlobMigrationError> {
    let relation = plan.verify()?;
    let plan_id = plan.plan_id()?;
    let verified_source = verify_source_matches_plan(plan, source)?;
    verified_source.blob.verify_bytes(source_payload_bytes)?;
    let waiver_id = verify_waiver_requirement(plan, relation, waiver, policy_ctx)?;

    check_bounded_label(executor.signer_id, "executor_signer_id", MAX_REASON_BYTES)?;
    let executor_pk = executor.signing_key.verifying_key().to_bytes();
    let _ = verify_migration_public_key(&executor_pk, "executor_pk")?;

    let source_ctx = BlobSealContext {
        logical_id: verified_source.blob.logical_id,
        media_type: &verified_source.blob.media_type,
        encryption: plan.payload.source_encryption,
        tier: &plan.payload.source_tier,
        residency_scope: &plan.payload.source_residency,
    };
    let target_ctx = BlobSealContext {
        logical_id: verified_source.blob.logical_id,
        media_type: &verified_source.blob.media_type,
        encryption: plan.payload.target_encryption,
        tier: &plan.payload.target_tier,
        residency_scope: &plan.payload.target_residency,
    };

    let reencrypted = reencrypt_blob_payload(
        source_payload_bytes,
        keys.source_key,
        &source_ctx,
        keys.target_key,
        &target_ctx,
        &plan.payload.plan_nonce,
    )?;

    let target_blob = BlobObjectV1 {
        logical_id: verified_source.blob.logical_id,
        content_id: reencrypted.target_content_id,
        bao_chunk_log: verified_source.blob.bao_chunk_log,
        byte_len: reencrypted.target_payload.len() as u64,
        media_type: verified_source.blob.media_type.clone(),
        encryption: plan.payload.target_encryption,
        residency_scope: plan.payload.target_residency.clone(),
        metadata: verified_source.blob.metadata.clone(),
    };
    target_blob.validate()?;
    plan.payload.target_tier.validate_for_blob(&target_blob)?;

    let target_blob_cbor = target_blob.payload_bytes()?;
    let target_payload_id = PayloadId::of(HashProfile::RawBlake3_256, &target_blob_cbor)
        .map_err(crate::signed_envelope::EnvelopeError::Id)?;

    let body = Body {
        domain: BLOB_OBJECT_DOMAIN.to_owned(),
        context: format!("{MIGRATION_TARGET_CONTEXT_PREFIX}{}", plan_id.to_hex()),
        subject: Some(target_blob.content_id),
        graph: verified_source.envelope.body.graph,
        predecessor: Some(verified_source.id),
        signer_id: executor.signer_id.to_owned(),
        key: executor_pk,
        suite: SUITE_ED25519.to_owned(),
        payload_id: target_payload_id,
        payload_length: target_blob_cbor.len() as u64,
    };
    let target_envelope = Envelope::sign(body, target_blob_cbor, executor.signing_key)?;
    let target_object = open_blob_object(target_envelope, &ProfileDispatch::default())?;

    let succeeds_edge = BlobLineageEdge {
        from: verified_source.id,
        to: target_object.id,
        kind: BlobLineageKind::Succeeds,
    };
    let succeeds_edge_digest =
        verify_lineage_in_graph(&verified_source, &target_object, &succeeds_edge)?;

    let receipt_payload = BlobMigrationReceiptPayload {
        v: BLOB_MIGRATION_WIRE_VERSION,
        plan_id,
        logical_id: verified_source.blob.logical_id,
        source_object_id: verified_source.id,
        target_object_id: target_object.id,
        source_content_id: verified_source.blob.content_id,
        target_content_id: target_object.blob.content_id,
        plaintext_content_id: reencrypted.plaintext_content_id,
        plaintext_byte_len: reencrypted.plaintext_byte_len,
        target_byte_len: target_object.blob.byte_len,
        source_encryption: plan.payload.source_encryption,
        target_encryption: plan.payload.target_encryption,
        source_tier: plan.payload.source_tier.clone(),
        target_tier: plan.payload.target_tier.clone(),
        source_residency: plan.payload.source_residency.clone(),
        target_residency: plan.payload.target_residency.clone(),
        waiver_id,
        succeeds_edge_digest,
        executor_pk,
    };
    let receipt = BlobMigrationReceipt::sign(receipt_payload, executor.signing_key)?;

    verify_blob_migration(
        plan,
        waiver,
        policy_ctx,
        &verified_source,
        &target_object,
        &succeeds_edge,
        &receipt,
    )?;

    Ok(BlobMigrationOutcome {
        target_object,
        target_payload_bytes: reencrypted.target_payload,
        succeeds_edge,
        receipt,
    })
}

fn verify_blob_migration_opened(
    plan: &BlobMigrationPlan,
    waiver: Option<&ResidencyWaiver>,
    policy_ctx: &BlobMigrationPolicyContext<'_>,
    source: &OpenedBlobObject,
    target: &OpenedBlobObject,
    succeeds_edge: &BlobLineageEdge,
    receipt: &BlobMigrationReceipt,
) -> Result<(OpenedBlobObject, OpenedBlobObject), BlobMigrationError> {
    let relation = plan.verify()?;
    let plan_id = plan.plan_id()?;
    let verified_source = verify_source_matches_plan(plan, source)?;
    let expected_waiver_id = verify_waiver_requirement(plan, relation, waiver, policy_ctx)?;

    let verified_target = open_blob_object(target.envelope.clone(), &ProfileDispatch::default())?;
    ensure_receipt_field(verified_target.id == target.id, "target_object_id")?;
    ensure_receipt_field(verified_target.blob == target.blob, "target.blob")?;
    plan.payload
        .target_tier
        .validate_for_blob(&verified_target.blob)?;

    let expected_context = format!("{MIGRATION_TARGET_CONTEXT_PREFIX}{}", plan_id.to_hex());
    ensure_receipt_field(
        verified_target.envelope.body.context == expected_context,
        "target.body.context",
    )?;
    ensure_receipt_field(
        verified_target.envelope.body.predecessor == Some(verified_source.id),
        "target.body.predecessor",
    )?;
    ensure_receipt_field(
        verified_target.envelope.body.graph == verified_source.envelope.body.graph,
        "target.body.graph",
    )?;
    ensure_receipt_field(
        verified_target.blob.logical_id == verified_source.blob.logical_id
            && verified_target.blob.bao_chunk_log == verified_source.blob.bao_chunk_log
            && verified_target.blob.media_type == verified_source.blob.media_type
            && verified_target.blob.metadata == verified_source.blob.metadata,
        "target.blob.metadata",
    )?;
    ensure_receipt_field(
        verified_target.blob.encryption == plan.payload.target_encryption,
        "target_encryption",
    )?;
    ensure_receipt_field(
        verified_target.blob.residency_scope == plan.payload.target_residency,
        "target_residency",
    )?;

    let edge_digest = verify_lineage_in_graph(&verified_source, &verified_target, succeeds_edge)?;
    receipt.verify()?;
    let rp = &receipt.payload;
    ensure_receipt_field(rp.plan_id == plan_id, "plan_id")?;
    ensure_receipt_field(
        rp.logical_id == verified_source.blob.logical_id,
        "logical_id",
    )?;
    ensure_receipt_field(
        rp.source_object_id == verified_source.id,
        "source_object_id",
    )?;
    ensure_receipt_field(
        rp.target_object_id == verified_target.id,
        "target_object_id",
    )?;
    ensure_receipt_field(
        rp.source_content_id == verified_source.blob.content_id,
        "source_content_id",
    )?;
    ensure_receipt_field(
        rp.target_content_id == verified_target.blob.content_id,
        "target_content_id",
    )?;
    ensure_receipt_field(
        rp.target_byte_len == verified_target.blob.byte_len,
        "target_byte_len",
    )?;
    if plan.payload.source_encryption.is_plaintext() {
        if rp.plaintext_byte_len != verified_source.blob.byte_len {
            return Err(BlobMigrationError::PlaintextHashMismatch);
        }
    } else if verified_source.blob.byte_len != rp.target_byte_len {
        return Err(BlobMigrationError::PlaintextHashMismatch);
    }
    ensure_receipt_field(
        rp.source_encryption == plan.payload.source_encryption
            && rp.target_encryption == plan.payload.target_encryption,
        "encryption",
    )?;
    ensure_receipt_field(
        rp.source_tier == plan.payload.source_tier && rp.target_tier == plan.payload.target_tier,
        "tier",
    )?;
    ensure_receipt_field(
        rp.source_residency == plan.payload.source_residency
            && rp.target_residency == plan.payload.target_residency,
        "residency",
    )?;
    ensure_receipt_field(rp.waiver_id == expected_waiver_id, "waiver_id")?;
    ensure_receipt_field(
        rp.succeeds_edge_digest == edge_digest,
        "succeeds_edge_digest",
    )?;
    ensure_receipt_field(
        rp.executor_pk == verified_target.envelope.body.key,
        "executor_pk",
    )?;
    Ok((verified_source, verified_target))
}

/// Zero-key cryptographic verification of a completed migration's plan, optional
/// waiver, source/target `id.blob/v1` envelopes, `id/succeeds` lineage edge,
/// and signed [`BlobMigrationReceipt`].
pub fn verify_blob_migration(
    plan: &BlobMigrationPlan,
    waiver: Option<&ResidencyWaiver>,
    policy_ctx: &BlobMigrationPolicyContext<'_>,
    source: &OpenedBlobObject,
    target: &OpenedBlobObject,
    succeeds_edge: &BlobLineageEdge,
    receipt: &BlobMigrationReceipt,
) -> Result<(), BlobMigrationError> {
    let _ = verify_blob_migration_opened(
        plan,
        waiver,
        policy_ctx,
        source,
        target,
        succeeds_edge,
        receipt,
    )?;
    Ok(())
}

/// Full end-to-end cryptographic verification including decrypting both source
/// and target payload bytes and asserting plaintext digest preservation plus
/// ciphertext digest change on encrypted transitions.
pub fn verify_blob_migration_with_payloads(
    plan: &BlobMigrationPlan,
    waiver: Option<&ResidencyWaiver>,
    policy_ctx: &BlobMigrationPolicyContext<'_>,
    artifacts: &BlobMigrationArtifacts<'_>,
    payloads: &BlobMigrationPayloads<'_>,
    keys: &BlobMigrationKeyPair<'_>,
) -> Result<(), BlobMigrationError> {
    let (verified_source, verified_target) = verify_blob_migration_opened(
        plan,
        waiver,
        policy_ctx,
        artifacts.source,
        artifacts.target,
        artifacts.succeeds_edge,
        artifacts.receipt,
    )?;

    verified_source
        .blob
        .verify_bytes(payloads.source_payload_bytes)?;
    verified_target
        .blob
        .verify_bytes(payloads.target_payload_bytes)?;

    let source_ctx = BlobSealContext {
        logical_id: verified_source.blob.logical_id,
        media_type: &verified_source.blob.media_type,
        encryption: plan.payload.source_encryption,
        tier: &plan.payload.source_tier,
        residency_scope: &plan.payload.source_residency,
    };
    let target_ctx = BlobSealContext {
        logical_id: verified_target.blob.logical_id,
        media_type: &verified_target.blob.media_type,
        encryption: plan.payload.target_encryption,
        tier: &plan.payload.target_tier,
        residency_scope: &plan.payload.target_residency,
    };

    let src_plain = Zeroizing::new(open_blob_payload(
        payloads.source_payload_bytes,
        keys.source_key,
        &source_ctx,
    )?);
    let dst_plain = Zeroizing::new(open_blob_payload(
        payloads.target_payload_bytes,
        keys.target_key,
        &target_ctx,
    )?);

    let src_cid = raw_content_id(&src_plain);
    let dst_cid = raw_content_id(&dst_plain);
    if src_cid != dst_cid
        || src_plain.len() != dst_plain.len()
        || src_cid != artifacts.receipt.payload.plaintext_content_id
        || (src_plain.len() as u64) != artifacts.receipt.payload.plaintext_byte_len
    {
        return Err(BlobMigrationError::PlaintextHashMismatch);
    }

    if !plan.payload.target_encryption.is_plaintext()
        && verified_target.blob.content_id == verified_source.blob.content_id
    {
        return Err(BlobMigrationError::CiphertextUnchanged);
    }

    Ok(())
}
