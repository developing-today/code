#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::id_shape::{DerivedId, DerivedKind, Id, IdShape};

#[test]
fn derived_id_roundtrips_all_registered_kinds() {
    let kinds = [
        DerivedKind::Name,
        DerivedKind::Numeric,
        DerivedKind::Stream,
        DerivedKind::SignedWorld,
    ];
    for kind in kinds {
        assert_eq!(DerivedKind::from_token(kind.token()), Some(kind));
        let derived = DerivedId::new(kind, b"valid-utf8-payload".to_vec()).unwrap();
        assert_eq!(derived.kind(), kind);
        assert_eq!(derived.payload(), b"valid-utf8-payload");
        let id = Id::Derived(derived);
        assert_eq!(id.shape(), IdShape::Derived);
        assert_eq!(Id::parse_bytes(&id.to_bytes()).unwrap(), id);
        assert_eq!(Id::parse_text(&id.to_text()).unwrap(), id);
    }
}
