#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::term::{ObjectRef, Term};
use id_core::graph::version::{
    LegacySupersede, SucceedsEdge, Version, VersionError, adapt_supersede,
};
use id_core::id_shape::{ContentId, HashProfile};

const fn cref(byte: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [byte; 32]))
}

fn ver(byte: u8, obj: &[u8], schema: u64) -> Version {
    Version {
        id: cref(byte),
        logical_object: Term::typed(1, obj.to_vec()),
        schema,
    }
}

#[test]
fn adapt_supersede_accepts_valid_pair_and_rejects_every_unproven_case() {
    let prev = ver(1, b"post", 1);
    let repl = ver(2, b"post", 1);
    let sup = LegacySupersede {
        previous: cref(1),
        replacement: cref(2),
    };

    assert_eq!(
        adapt_supersede(&sup, &prev, &repl, true),
        Ok(SucceedsEdge::new(cref(1), cref(2)))
    );

    // same_signer == false
    assert!(matches!(
        adapt_supersede(&sup, &prev, &repl, false),
        Err(VersionError::NotEquivalent(_))
    ));
    // mismatched version identity
    assert!(matches!(
        adapt_supersede(&sup, &prev, &ver(3, b"post", 1), true),
        Err(VersionError::NotEquivalent(_))
    ));
    // self-replacement
    let self_sup = LegacySupersede {
        previous: cref(1),
        replacement: cref(1),
    };
    assert!(matches!(
        adapt_supersede(&self_sup, &prev, &prev, true),
        Err(VersionError::NotEquivalent(_))
    ));
    // different logical objects
    assert!(matches!(
        adapt_supersede(&sup, &prev, &ver(2, b"other", 1), true),
        Err(VersionError::NotEquivalent(_))
    ));
    // different schemas
    assert!(matches!(
        adapt_supersede(&sup, &prev, &ver(2, b"post", 2), true),
        Err(VersionError::NotEquivalent(_))
    ));
}
