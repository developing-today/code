#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_store::setup_custody::FileKeyCustody`
//! (#20411, design #5884 §3, #4405).

use std::path::PathBuf;

use id_store::setup_custody::FileKeyCustody;

#[test]
fn file_key_custody_path_debug_and_eq_invariants() {
    let a = FileKeyCustody::new(PathBuf::from("/tmp/example-key"));
    let b = FileKeyCustody::new("/tmp/example-key");
    assert_eq!(a, b);
    assert_eq!(a.path(), std::path::Path::new("/tmp/example-key"));
    assert!(format!("{a:?}").contains("FileKeyCustody"));
}

#[cfg(unix)]
mod unix_proptests {
    use std::os::unix::fs::PermissionsExt as _;

    use ed25519_dalek::SigningKey;
    use id_core::setup_ceremony::KeyCustody;
    use id_store::setup_custody::FileKeyCustody;
    use proptest::prelude::*;

    fn file_mode(path: &std::path::Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    proptest! {
        #[test]
        fn create_load_roundtrip_and_never_overwrite(
            seed_a in prop::array::uniform32(any::<u8>()),
            seed_b in prop::array::uniform32(any::<u8>()),
        ) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("native-id.key");
            let mut custody = FileKeyCustody::new(&path);

            prop_assert!(custody.load().unwrap().is_none());

            let key_a = SigningKey::from_bytes(&seed_a);
            custody.create(&key_a).unwrap();
            prop_assert_eq!(file_mode(&path), 0o600);
            prop_assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);

            let loaded = custody.load().unwrap().expect("key must exist after create");
            prop_assert_eq!(loaded.to_bytes(), seed_a);

            // Second create must always fail without overwriting the held key.
            let key_b = SigningKey::from_bytes(&seed_b);
            let err = custody.create(&key_b).expect_err("create must never overwrite");
            prop_assert!(err.0.contains("already exists"));
            let still_a = custody.load().unwrap().expect("original key must remain intact");
            prop_assert_eq!(still_a.to_bytes(), seed_a);
        }

        #[test]
        fn load_rejects_every_non_32_byte_length(
            payload in prop::collection::vec(any::<u8>(), 0..=256)
                .prop_filter("length must not be 32", |v| v.len() != 32),
        ) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("bad-len.key");
            std::fs::write(&path, &payload).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();

            let custody = FileKeyCustody::new(&path);
            let err = custody.load().expect_err("non-32-byte key file must be refused");
            prop_assert!(err.0.contains(&format!("{} bytes", payload.len())), "expected byte-length message");
        }

        #[test]
        fn load_tightens_any_group_or_other_permission_bits(
            seed in prop::array::uniform32(any::<u8>()),
            extra_bits in 1_u32..=0o077_u32,
        ) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("loose.key");
            std::fs::write(&path, seed).unwrap();
            let loose_mode = 0o600 | extra_bits;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(loose_mode)).unwrap();

            let custody = FileKeyCustody::new(&path);
            let loaded = custody.load().unwrap().expect("valid 32-byte key must load");
            prop_assert_eq!(loaded.to_bytes(), seed);
            prop_assert_eq!(file_mode(&path), 0o600);
        }

        #[test]
        fn destroy_is_idempotent_and_allows_recreation(
            seed_a in prop::array::uniform32(any::<u8>()),
            seed_b in prop::array::uniform32(any::<u8>()),
            extra_destroys in 0_usize..=3_usize,
        ) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("lifecycle.key");
            let mut custody = FileKeyCustody::new(&path);

            // Destroy before create is a no-op.
            custody.destroy().unwrap();

            let key_a = SigningKey::from_bytes(&seed_a);
            custody.create(&key_a).unwrap();
            custody.destroy().unwrap();
            for _ in 0..extra_destroys {
                custody.destroy().unwrap();
            }
            prop_assert!(custody.load().unwrap().is_none());

            // After destroy, a fresh key can be created cleanly.
            let key_b = SigningKey::from_bytes(&seed_b);
            custody.create(&key_b).unwrap();
            let loaded = custody.load().unwrap().expect("recreated key must load");
            prop_assert_eq!(loaded.to_bytes(), seed_b);
            prop_assert_eq!(file_mode(&path), 0o600);
        }
    }
}
