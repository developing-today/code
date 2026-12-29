#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::term::{KIND_TYPED, Term};

#[test]
fn typed_bytes_roundtrip_preserving_exact_bytes_and_opaque_type_tags() {
    assert_eq!(KIND_TYPED, 0);

    for (tag, bytes) in [
        (0u64, Vec::new()),
        (1, b"https://example.org/not-normalized/..".to_vec()),
        (237, vec![0xaa; 32]),
        (u64::MAX, vec![0x00, 0xff, 0x01]),
    ] {
        let term = Term::typed(tag, bytes.clone());
        assert!(term.object_ref().is_none());
        let encoded = term.to_bytes().unwrap();
        let decoded = Term::from_bytes(&encoded).unwrap();
        assert_eq!(decoded, term);
        assert_eq!(decoded.to_bytes().unwrap(), encoded);
    }

    assert_ne!(
        Term::typed(1, b"abc".to_vec()),
        Term::typed(2, b"abc".to_vec())
    );
}
