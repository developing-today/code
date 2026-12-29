#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Defensive offline-replay verification suite for `id_core::schema_version_reader` (Refs #31992).
//!
//! Validates the unknown-schema-version reader contract (IDEA-0507): inclusive
//! version resolution, fail-closed handling for unknown namespaces, exact byte
//! and BLAKE3 digest preservation across `reencode()`, digest-keyed deduplication
//! in `UnresolvedSet`, and lossless selective resolution on `UnresolvedSet::retry`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::schema_version_reader::{
    ReadOutcome, RetryHint, SchemaSupport, UnresolvedSet, read_resource,
};

fn support(namespace: &str, oldest: u64, newest: u64) -> SchemaSupport {
    SchemaSupport {
        namespace: namespace.to_owned(),
        versions: oldest..=newest,
    }
}

#[test]
fn supported_range_boundaries_resolve_inclusively_and_classify_outside_versions() {
    let sup = support("id.doc", 2, 4);

    for v in 2..=4 {
        assert_eq!(
            read_resource("id.doc", v, b"known-payload", &sup),
            ReadOutcome::Resolved { version: v }
        );
    }

    match read_resource("id.doc", 1, b"legacy-v1", &sup) {
        ReadOutcome::Unresolved(u) => {
            assert_eq!(
                u.retry(),
                RetryHint::Migration {
                    from: 1,
                    oldest_read: 2,
                }
            );
        }
        ReadOutcome::Resolved { .. } => panic!("dropped version 1 must not resolve"),
    }

    match read_resource("id.doc", 5, b"future-v5", &sup) {
        ReadOutcome::Unresolved(u) => {
            assert_eq!(
                u.retry(),
                RetryHint::NewerHost {
                    needs: 5,
                    reads_up_to: 4,
                }
            );
        }
        ReadOutcome::Resolved { .. } => panic!("future version 5 must not resolve"),
    }
}

#[test]
fn unknown_namespace_fails_closed_with_newer_host_reads_up_to_zero() {
    let sup = support("id.doc", 2, 4);

    for version in [0_u64, 1, 3, 9] {
        match read_resource("foreign.ns", version, b"opaque", &sup) {
            ReadOutcome::Unresolved(u) => {
                assert_eq!(u.namespace(), "foreign.ns");
                assert_eq!(u.version(), version);
                assert_eq!(
                    u.retry(),
                    RetryHint::NewerHost {
                        needs: version,
                        reads_up_to: 0,
                    }
                );
            }
            ReadOutcome::Resolved { .. } => {
                panic!("foreign namespace must never resolve under id.doc support");
            }
        }
    }
}

#[test]
fn unresolved_resource_preserves_exact_bytes_and_blake3_digest() {
    let sup = support("id.doc", 1, 1);
    let binary_payload: &[u8] = &[0x00, 0xff, 0xfe, 0x80, 0x01, 0x7f, 0x00];

    for payload in [binary_payload, b"".as_slice()] {
        match read_resource("id.doc", 7, payload, &sup) {
            ReadOutcome::Unresolved(u) => {
                assert_eq!(u.namespace(), "id.doc");
                assert_eq!(u.version(), 7);
                assert_eq!(u.original(), payload);
                assert_eq!(u.reencode(), payload);
                assert_eq!(u.digest(), blake3::hash(payload).as_bytes());
            }
            ReadOutcome::Resolved { .. } => panic!("version 7 must remain unresolved"),
        }
    }
}

#[test]
fn unresolved_set_deduplicates_by_digest_without_dropping_distinct_payloads() {
    let sup = support("id.doc", 1, 2);
    let mut set = UnresolvedSet::new();
    assert!(set.is_empty());
    assert_eq!(set.len(), 0);

    let ReadOutcome::Unresolved(first) = read_resource("id.doc", 5, b"same-bytes", &sup) else {
        panic!("expected unresolved");
    };
    let ReadOutcome::Unresolved(dup) = read_resource("id.doc", 5, b"same-bytes", &sup) else {
        panic!("expected unresolved");
    };
    let ReadOutcome::Unresolved(distinct) = read_resource("id.doc", 5, b"other-bytes", &sup) else {
        panic!("expected unresolved");
    };

    set.keep(first);
    set.keep(dup);
    assert_eq!(set.len(), 1);
    assert!(!set.is_empty());

    set.keep(distinct);
    assert_eq!(set.len(), 2);
}

#[test]
fn retry_resolves_only_newly_supported_and_keeps_remaining_losslessly() {
    let initial = support("id.doc", 2, 3);
    let mut set = UnresolvedSet::new();

    for (v, payload) in [
        (1_u64, b"v1-bytes".as_slice()),
        (4_u64, b"v4-bytes".as_slice()),
        (6_u64, b"v6-bytes".as_slice()),
    ] {
        let ReadOutcome::Unresolved(u) = read_resource("id.doc", v, payload, &initial) else {
            panic!("expected unresolved for v{v}");
        };
        set.keep(u);
    }
    assert_eq!(set.len(), 3);

    // Widen upper bound to 5: only v4 resolves; v1 and v6 stay held.
    let step1 = set.retry(&support("id.doc", 2, 5));
    assert_eq!(step1, vec![(4, b"v4-bytes".to_vec())]);
    assert_eq!(set.len(), 2);

    // Widen lower bound to 1: v1 resolves; v6 still stays held.
    let step2 = set.retry(&support("id.doc", 1, 5));
    assert_eq!(step2, vec![(1, b"v1-bytes".to_vec())]);
    assert_eq!(set.len(), 1);

    // Widen upper bound to 6: final held resource resolves.
    let step3 = set.retry(&support("id.doc", 1, 6));
    assert_eq!(step3, vec![(6, b"v6-bytes".to_vec())]);
    assert!(set.is_empty());
}

#[test]
fn retry_for_one_namespace_never_drops_resources_from_another_namespace() {
    let doc_v1 = support("id.doc", 1, 1);
    let media_v1 = support("id.media", 1, 1);
    let mut set = UnresolvedSet::new();

    let ReadOutcome::Unresolved(doc_u) = read_resource("id.doc", 5, b"doc-v5", &doc_v1) else {
        panic!("expected unresolved doc");
    };
    let ReadOutcome::Unresolved(media_u) = read_resource("id.media", 2, b"media-v2", &media_v1)
    else {
        panic!("expected unresolved media");
    };
    set.keep(doc_u);
    set.keep(media_u);
    assert_eq!(set.len(), 2);

    let resolved_media = set.retry(&support("id.media", 1, 3));
    assert_eq!(resolved_media, vec![(2, b"media-v2".to_vec())]);
    assert_eq!(set.len(), 1);

    let resolved_doc = set.retry(&support("id.doc", 1, 5));
    assert_eq!(resolved_doc, vec![(5, b"doc-v5".to_vec())]);
    assert!(set.is_empty());
}
