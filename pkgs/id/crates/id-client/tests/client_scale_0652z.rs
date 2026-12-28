//! Integration tests for id-client Android Keystore/StrongBox enrollment posture (Refs #7938, #15842).

use id_client::enrollment::{
    DOC_DERIVED_DIRECT_ED25519_API, StoragePosture, WrappingKeyLevel,
    direct_keystore_ed25519_supported,
};

#[test]
fn direct_keystore_ed25519_api_threshold_matches_doc_derived_constant() {
    assert_eq!(DOC_DERIVED_DIRECT_ED25519_API, 33);
    assert!(!direct_keystore_ed25519_supported(28));
    assert!(!direct_keystore_ed25519_supported(32));
    assert!(direct_keystore_ed25519_supported(33));
    assert!(direct_keystore_ed25519_supported(35));
}

#[test]
fn storage_posture_and_wrapping_key_level_invariants_are_honest() {
    assert!(WrappingKeyLevel::StrongBox.is_hardware_backed());
    assert_eq!(WrappingKeyLevel::StrongBox.label(), "strongbox");

    assert!(WrappingKeyLevel::Tee.is_hardware_backed());
    assert_eq!(WrappingKeyLevel::Tee.label(), "tee");

    assert!(!WrappingKeyLevel::Software.is_hardware_backed());
    assert_eq!(WrappingKeyLevel::Software.label(), "software");

    let direct = StoragePosture::DirectHardwareEd25519;
    assert!(direct.is_hardware_backed());
    assert!(!direct.is_enveloped());
    assert_eq!(direct.wrapping_level(), None);

    let strongbox_env = StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::StrongBox);
    assert!(strongbox_env.is_hardware_backed());
    assert!(strongbox_env.is_enveloped());
    assert_eq!(
        strongbox_env.wrapping_level(),
        Some(WrappingKeyLevel::StrongBox)
    );

    let tee_env = StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::Tee);
    assert!(tee_env.is_hardware_backed());
    assert!(tee_env.is_enveloped());
    assert_eq!(tee_env.wrapping_level(), Some(WrappingKeyLevel::Tee));

    let sw_env = StoragePosture::EnvelopedSoftwareWrap;
    assert!(!sw_env.is_hardware_backed());
    assert!(sw_env.is_enveloped());
    assert_eq!(sw_env.wrapping_level(), Some(WrappingKeyLevel::Software));
}
