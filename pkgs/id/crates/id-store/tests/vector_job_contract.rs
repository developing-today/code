#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::vector_job::{
    EnqueueOutcome, JobKey, JobPhase, PipelineIdentity, VectorJobError, VectorJobQueue,
};

#[test]
fn vector_job_queue_enforces_idempotency_and_dead_letters_after_max_attempts() {
    let mut queue = VectorJobQueue::new(2);
    let pipeline = PipelineIdentity {
        provider: "test-provider".to_owned(),
        model: "embed-v1".to_owned(),
        model_revision: "1.0".to_owned(),
        preprocess_revision: "1".to_owned(),
    };
    let key = JobKey {
        content_id: [1u8; 32],
        source_version: 1,
        pipeline,
    };
    let idem = [9u8; 32];

    assert_eq!(
        queue
            .enqueue(
                key.content_id,
                key.source_version,
                key.pipeline.clone(),
                idem
            )
            .unwrap(),
        EnqueueOutcome::Queued(key.clone())
    );
    assert_eq!(
        queue
            .enqueue(
                key.content_id,
                key.source_version,
                key.pipeline.clone(),
                idem
            )
            .unwrap(),
        EnqueueOutcome::Duplicate(key.clone())
    );
    assert_eq!(
        queue
            .enqueue(
                key.content_id,
                key.source_version,
                key.pipeline.clone(),
                [8u8; 32]
            )
            .unwrap(),
        EnqueueOutcome::Duplicate(key.clone())
    );
    assert!(matches!(
        queue.enqueue([2u8; 32], 1, key.pipeline.clone(), idem),
        Err(VectorJobError::IdempotencyKeyConflict(_))
    ));

    queue.claim(&key).unwrap();
    assert_eq!(queue.phase(&key), Some(JobPhase::Claimed));
    assert_eq!(queue.fail(&key).unwrap(), JobPhase::Queued);

    queue.claim(&key).unwrap();
    assert_eq!(queue.fail(&key).unwrap(), JobPhase::DeadLettered);
    assert_eq!(queue.dead_lettered().len(), 1);
    assert_eq!(queue.attempts(&key), Some(2));
}
