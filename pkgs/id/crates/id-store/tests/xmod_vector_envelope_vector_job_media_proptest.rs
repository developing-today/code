//! Cross-module property-based integration tests spanning `vector_envelope`,
//! `vector_job`, and `media` (#4405).
//!
//! Invariants verified:
//! 1. End-to-end media ingest (`MediaStream` -> `MediaRef`) into signed vector
//!    envelope registration (`EnvelopeArtifactVerifier` / `VectorArtifactConsumer`)
//!    and `VectorJobQueue` completion under both `RawBlake3_256` and
//!    `AtlasChunkSha256Utf8` payload profiles.
//! 2. Unregistered envelopes, mismatched media subjects, tampered vector digests,
//!    and mismatched source versions fail closed before indexing (`vector_count() == 0`).
//! 3. `VectorJobQueue` idempotent enqueue (`EnqueueOutcome::Queued` vs `Duplicate`),
//!    attempt counting, and exact `max_attempts` transition to `JobPhase::DeadLettered`.
//! 4. `pipeline_context` canonical formatting and rejection of empty or `|`-containing
//!    `PipelineIdentity` fields.
//! 5. `MediaStream` backpressure (`StreamError::Backpressure`), byte-ceiling
//!    enforcement (`MediaError::Oversize`) without mutating buffer/credit, and
//!    `finish_discarded` termination (`StreamError::AlreadyEnded`).
//! 6. `derived_refcount` live-reference counting across active/removed `MediaRecord`s
//!    and `gc_eligible` `GC_GRACE_MS` boundary behavior without underflow.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use p2panda_core::Hash;
use proptest::prelude::*;

use id_core::id_shape::{ContentId as IdContentId, HashProfile};
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

use id_store::media::{
    GC_GRACE_MS, MediaError, MediaRecord, MediaRef, MediaSort, MediaStream, StreamEnd, StreamError,
    derived_refcount, gc_eligible,
};
use id_store::vector_envelope::{
    VECTOR_ARTIFACT_DOMAIN, VectorArtifactConsumer, derived_artifact, pipeline_context,
};
use id_store::vector_job::{
    EnqueueOutcome, IndexOutcome, JobKey, JobPhase, PipelineIdentity, VectorJobError,
    VectorJobQueue,
};

fn default_pipeline() -> PipelineIdentity {
    PipelineIdentity {
        provider: "bge".to_owned(),
        model: "bge-m3".to_owned(),
        model_revision: "1.0".to_owned(),
        preprocess_revision: "chunk-v2".to_owned(),
    }
}

fn signing_key(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

fn sort_and_mime(idx: usize) -> (MediaSort, &'static str) {
    match idx % 3 {
        0 => (MediaSort::Image, "image/png"),
        1 => (MediaSort::Audio, "audio/ogg"),
        _ => (MediaSort::Video, "video/mp4"),
    }
}

fn stream_chunks_to_media_ref(
    sort: MediaSort,
    mime: &str,
    chunks: &[Vec<u8>],
    credit_window: usize,
) -> MediaRef {
    // Production rule (media.rs check): audio carries no dimensions,
    // images carry no duration.
    let (width, height, duration_ms) = match sort {
        MediaSort::Audio => (None, None, Some(60_000)),
        MediaSort::Image => (Some(640), Some(480), None),
        MediaSort::Video => (Some(640), Some(480), Some(60_000)),
    };
    let mut stream = MediaStream::new(
        sort,
        mime,
        width,
        height,
        duration_ms,
        1_700_000_000,
        credit_window,
    );
    for chunk in chunks {
        if stream.credit() == 0 {
            stream.grant_credit(1);
        }
        stream.push_frame(chunk).unwrap();
    }
    let media_ref = stream.finish_artifact().unwrap();
    assert!(matches!(stream.end(), Some(StreamEnd::Artifact(_))));
    assert!(stream.is_terminated());
    media_ref
}

fn build_signed_envelope(
    key: &SigningKey,
    pipeline: &PipelineIdentity,
    content_id: [u8; 32],
    source_version: u64,
    profile: HashProfile,
    payload: &[u8],
) -> Envelope {
    let body = Body {
        domain: VECTOR_ARTIFACT_DOMAIN.to_owned(),
        context: pipeline_context(pipeline, source_version).unwrap(),
        subject: Some(IdContentId::new(HashProfile::RawBlake3_256, content_id)),
        graph: None,
        predecessor: None,
        signer_id: "embed-service".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(profile, payload).unwrap(),
        payload_length: u64::try_from(payload.len()).unwrap(),
    };
    Envelope::sign(body, payload.to_vec(), key).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_media_stream_to_signed_vector_envelope_and_queue_completion(
        sort_idx in 0usize..3,
        chunks in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=128), 1..=5),
        credit_window in 0usize..=4,
        source_version in 1u64..10_000,
        use_legacy_profile in any::<bool>(),
        vec_text in "[a-zA-Z0-9 _-]{1,64}",
        key_seed in 1u8..250,
    ) {
        let (sort, mime) = sort_and_mime(sort_idx);
        let concat: Vec<u8> = chunks.iter().flat_map(|c| c.iter().copied()).collect();
        let media_ref = stream_chunks_to_media_ref(sort, mime, &chunks, credit_window);
        prop_assert!(media_ref.check().is_ok());
        prop_assert!(media_ref.verify_content(&concat).is_ok());

        let content_id: [u8; 32] = *media_ref.blob_hash().as_bytes();
        let pipeline = default_pipeline();
        let profile = if use_legacy_profile {
            HashProfile::AtlasChunkSha256Utf8
        } else {
            HashProfile::RawBlake3_256
        };
        let payload = vec_text.as_bytes();
        let key = signing_key(key_seed);
        let envelope = build_signed_envelope(
            &key,
            &pipeline,
            content_id,
            source_version,
            profile,
            payload,
        );
        let expected_digest = *envelope.body.payload_id.content_id().digest();
        let artifact = derived_artifact(&envelope, content_id, source_version, pipeline.clone()).unwrap();

        let mut consumer = VectorArtifactConsumer::new(VectorJobQueue::new(3));
        let job_key = JobKey {
            content_id,
            source_version,
            pipeline: pipeline.clone(),
        };
        let enq = consumer
            .queue_mut()
            .enqueue(content_id, source_version, pipeline.clone(), [key_seed; 32])
            .unwrap();
        prop_assert_eq!(enq, EnqueueOutcome::Queued(job_key.clone()));
        consumer.queue_mut().claim(&job_key).unwrap();

        prop_assert!(consumer.register_envelope(envelope));
        let outcome = consumer.complete(&job_key, &artifact).unwrap();
        prop_assert!(matches!(outcome, IndexOutcome::Indexed(_)));
        prop_assert_eq!(consumer.queue().phase(&job_key), Some(JobPhase::Indexed));
        prop_assert_eq!(consumer.queue().vector_count(), 1);

        let stored = consumer.queue().vector(&content_id, &pipeline).unwrap();
        prop_assert_eq!(stored.vector_digest, expected_digest);
        prop_assert_eq!(stored.source_version, source_version);

        // Re-completing an already indexed job returns AlreadyIndexed without duplicating.
        let replay = consumer.complete(&job_key, &artifact).unwrap();
        prop_assert!(matches!(replay, IndexOutcome::AlreadyIndexed(_)));
        prop_assert_eq!(consumer.queue().vector_count(), 1);
    }

    #[test]
    fn prop_unregistered_tampered_or_wrong_subject_envelope_fails_closed(
        media_bytes in prop::collection::vec(any::<u8>(), 1..=128),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        source_version in 1u64..1000,
    ) {
        let media_ref = MediaRef::for_bytes(
            MediaSort::Image,
            "image/png",
            &media_bytes,
            Some(100),
            Some(100),
            None,
            1_700_000_000,
        )
        .unwrap();
        let content_id: [u8; 32] = *media_ref.blob_hash().as_bytes();
        let pipeline = default_pipeline();
        let key = signing_key(42);
        let envelope = build_signed_envelope(
            &key,
            &pipeline,
            content_id,
            source_version,
            HashProfile::RawBlake3_256,
            &payload,
        );
        let artifact = derived_artifact(&envelope, content_id, source_version, pipeline.clone()).unwrap();

        let mut consumer = VectorArtifactConsumer::new(VectorJobQueue::new(3));
        let job_key = JobKey {
            content_id,
            source_version,
            pipeline: pipeline.clone(),
        };
        consumer
            .queue_mut()
            .enqueue(content_id, source_version, pipeline.clone(), [1u8; 32])
            .unwrap();
        consumer.queue_mut().claim(&job_key).unwrap();

        // 1. Unregistered envelope fails closed with InvalidSignature.
        let unregistered = consumer.complete(&job_key, &artifact);
        prop_assert!(matches!(unregistered, Err(VectorJobError::InvalidSignature { .. })), "assertion failed");
        prop_assert_eq!(consumer.queue().vector_count(), 0);

        // 2. Register envelope signed for a different content_id -> InvalidSignature.
        let mut flipped_content = content_id;
        flipped_content[0] ^= 0xFF;
        let wrong_subj_env = build_signed_envelope(
            &key,
            &pipeline,
            flipped_content,
            source_version,
            HashProfile::RawBlake3_256,
            &payload,
        );
        let wrong_subj_art = derived_artifact(&wrong_subj_env, content_id, source_version, pipeline.clone()).unwrap();
        prop_assert!(consumer.register_envelope(wrong_subj_env));
        let bad_subj = consumer.complete(&job_key, &wrong_subj_art);
        prop_assert!(matches!(bad_subj, Err(VectorJobError::InvalidSignature { .. })), "assertion failed");
        prop_assert_eq!(consumer.queue().vector_count(), 0);

        // 3. Register genuine envelope, then tamper with vector_digest -> InvalidSignature.
        prop_assert!(consumer.register_envelope(envelope));
        let mut tampered_digest = artifact.clone();
        tampered_digest.vector_digest[0] ^= 0x01;
        let bad_digest = consumer.complete(&job_key, &tampered_digest);
        prop_assert!(matches!(bad_digest, Err(VectorJobError::InvalidSignature { .. })), "assertion failed");

        // 4. Tamper with source_version -> LineageMismatch.
        let mut tampered_ver = artifact;
        tampered_ver.source_version = source_version.saturating_add(1);
        let bad_ver = consumer.complete(&job_key, &tampered_ver);
        prop_assert_eq!(bad_ver, Err(VectorJobError::LineageMismatch { key: job_key }));
        prop_assert_eq!(consumer.queue().vector_count(), 0);
    }

    #[test]
    fn prop_vector_job_retry_dead_letter_and_idempotent_enqueue(
        media_bytes in prop::collection::vec(any::<u8>(), 1..=64),
        max_attempts in 1u32..=5,
        source_version in 1u64..500,
    ) {
        let media_ref = MediaRef::for_bytes(
            MediaSort::Audio,
            "audio/ogg",
            &media_bytes,
            None,
            None,
            Some(1200),
            1_700_000_000,
        )
        .unwrap();
        let content_id: [u8; 32] = *media_ref.blob_hash().as_bytes();
        let pipeline = default_pipeline();
        let job_key = JobKey {
            content_id,
            source_version,
            pipeline: pipeline.clone(),
        };

        let mut queue = VectorJobQueue::new(max_attempts);
        let idem = [7u8; 32];
        prop_assert_eq!(
            queue.enqueue(content_id, source_version, pipeline.clone(), idem).unwrap(),
            EnqueueOutcome::Queued(job_key.clone())
        );
        prop_assert_eq!(
            queue.enqueue(content_id, source_version, pipeline, idem).unwrap(),
            EnqueueOutcome::Duplicate(job_key.clone())
        );

        for attempt in 1..=max_attempts {
            queue.claim(&job_key).unwrap();
            prop_assert_eq!(queue.phase(&job_key), Some(JobPhase::Claimed));
            prop_assert_eq!(queue.attempts(&job_key), Some(attempt));
            let phase = queue.fail(&job_key).unwrap();
            if attempt < max_attempts {
                prop_assert_eq!(phase, JobPhase::Queued);
            } else {
                prop_assert_eq!(phase, JobPhase::DeadLettered);
            }
        }

        prop_assert_eq!(queue.phase(&job_key), Some(JobPhase::DeadLettered));
        prop_assert_eq!(queue.dead_lettered(), vec![&job_key]);
    }

    #[test]
    fn prop_pipeline_context_rejects_empty_or_pipe_delimited_fields(
        provider in "[a-z0-9|]{0,8}",
        model in "[a-z0-9|]{0,8}",
        model_rev in "[a-z0-9|]{0,8}",
        prep_rev in "[a-z0-9|]{0,8}",
        source_version in 0u64..1000,
    ) {
        let pipeline = PipelineIdentity {
            provider: provider.clone(),
            model: model.clone(),
            model_revision: model_rev.clone(),
            preprocess_revision: prep_rev.clone(),
        };
        let invalid = [&provider, &model, &model_rev, &prep_rev]
            .iter()
            .any(|f| f.is_empty() || f.contains('|'));
        let ctx = pipeline_context(&pipeline, source_version);
        if invalid {
            prop_assert!(ctx.is_none());
        } else {
            let expected = format!("v1|{provider}|{model}|{model_rev}|{prep_rev}|{source_version}");
            prop_assert_eq!(ctx, Some(expected));
        }
    }

    #[test]
    fn prop_media_stream_ceiling_backpressure_and_discard_invariants(
        first_len in 1usize..=64,
        extra_len in 1usize..=64,
    ) {
        let ceiling = u64::try_from(first_len).unwrap();
        let mut stream = MediaStream::new(
            MediaSort::Video,
            "video/mp4",
            Some(320),
            Some(240),
            Some(500),
            1_700_000_000,
            0,
        )
        .with_ceiling(ceiling);
        prop_assert_eq!(stream.ceiling(), ceiling);

        let first_frame = vec![0xABu8; first_len];
        let extra_frame = vec![0xCDu8; extra_len];

        // 1. Zero credit causes Backpressure without buffering.
        prop_assert_eq!(stream.push_frame(&first_frame), Err(StreamError::Backpressure));
        prop_assert!(stream.buffered_bytes().is_empty());

        // 2. Grant 2 credits, admit first_frame cleanly.
        stream.grant_credit(2);
        stream.push_frame(&first_frame).unwrap();
        prop_assert_eq!(stream.buffered_bytes().len(), first_len);
        prop_assert_eq!(stream.credit(), 1);

        // 3. Pushing extra_frame breaches ceiling without mutating buffer or credit.
        let oversize = stream.push_frame(&extra_frame);
        prop_assert!(matches!(oversize, Err(StreamError::Media(MediaError::Oversize { .. }))), "assertion failed");
        prop_assert_eq!(stream.buffered_bytes().len(), first_len);
        prop_assert_eq!(stream.credit(), 1);

        // 4. Discarding terminates stream, clears buffer, and rejects subsequent pushes.
        stream.finish_discarded("aborted").unwrap();
        prop_assert!(stream.is_terminated());
        prop_assert!(stream.buffered_bytes().is_empty());
        prop_assert_eq!(stream.push_frame(&[1u8]), Err(StreamError::AlreadyEnded));
    }

    #[test]
    fn prop_media_ref_derived_refcount_and_gc_grace_boundary(
        media_bytes in prop::collection::vec(any::<u8>(), 1..=64),
        removed_flags in prop::collection::vec(any::<bool>(), 0..=12),
        zero_ref_since_ms in 1_000_000u64..10_000_000_000,
        delta_ms in 0u64..(GC_GRACE_MS * 2),
    ) {
        let media_ref = MediaRef::for_bytes(
            MediaSort::Image,
            "image/png",
            &media_bytes,
            Some(16),
            Some(16),
            None,
            zero_ref_since_ms,
        )
        .unwrap();
        let target_hash = media_ref.content;

        let records: Vec<MediaRecord> = removed_flags
            .iter()
            .enumerate()
            .map(|(i, &is_removed)| {
                let b = u8::try_from((i % 250) + 1).unwrap();
                MediaRecord {
                    id: Hash::from_bytes([b; 32]),
                    author: [b; 32],
                    media: media_ref.clone(),
                    removal: is_removed.then(|| Hash::from_bytes([b.wrapping_add(1); 32])),
                }
            })
            .collect();
        let expected_live = removed_flags.iter().filter(|&&r| !r).count();
        prop_assert_eq!(derived_refcount(&records, target_hash), expected_live);

        // GC eligibility at zero_ref_since_ms + delta_ms matches delta_ms >= GC_GRACE_MS.
        let now_ms = zero_ref_since_ms.saturating_add(delta_ms);
        prop_assert_eq!(gc_eligible(zero_ref_since_ms, now_ms), delta_ms >= GC_GRACE_MS);

        // Earlier clock never panics and is never GC-eligible.
        prop_assert!(!gc_eligible(zero_ref_since_ms, zero_ref_since_ms.saturating_sub(1)));
    }
}
