use atlas_embed::{EMBED_DIM, Error, MODEL_CONTEXT, PAD_ID, pairwise_sum_f32};

#[test]
fn embedder_constants_and_error_display_contract() {
    assert_eq!(MODEL_CONTEXT, 8192);
    assert_eq!(EMBED_DIM, 768);
    assert_eq!(PAD_ID, 0);

    let too_long = Error::TooLong { tokens: 9000 };
    assert!(too_long.to_string().contains("9000"));
    assert!(too_long.to_string().contains("8192"));

    assert!(Error::EmptyBatch.to_string().contains("empty batch"));
    assert!(Error::EmptyEntry { index: 3 }.to_string().contains("3"));
}

#[test]
fn pairwise_sum_f32_handles_small_medium_and_large_vectors() {
    assert_eq!(pairwise_sum_f32(&[]), 0.0);
    assert_eq!(pairwise_sum_f32(&[1.0, 2.0, 3.0]), 6.0);

    let medium = vec![1.0f32; 64];
    assert_eq!(pairwise_sum_f32(&medium), 64.0);

    let large = vec![0.5f32; 512];
    assert_eq!(pairwise_sum_f32(&large), 256.0);
}
