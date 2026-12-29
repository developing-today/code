#![cfg(feature = "generate")]

use fleet::generate::{
    ARTIFACT_ID_LEN, Algorithm, CONTRACT_VERSION, Classification, ENCODING_REGISTRY_VERSION,
    Format, MAX_RANDOM_BYTES,
};

#[test]
fn generate_contract_constants_and_classification_names() {
    assert_eq!(CONTRACT_VERSION, 1);
    assert_eq!(ENCODING_REGISTRY_VERSION, 1);
    assert_eq!(MAX_RANDOM_BYTES, 4096);
    assert_eq!(ARTIFACT_ID_LEN, 16);

    assert_eq!(Classification::Secret.as_str(), "secret");
    assert_eq!(Classification::Public.as_str(), "public");
}

#[test]
fn algorithm_and_format_variants_are_distinct() {
    let rand_alg = Algorithm::RandomBytes { len: 32 };
    assert!(!rand_alg.as_str().is_empty());
    assert!(!rand_alg.uses_signer());

    assert_ne!(Format::Raw, Format::Base16Lower);
    assert_ne!(Format::Base64UrlNoPad, Format::Base16Lower);
}
