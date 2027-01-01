//! Scalability bounds, derived set-ID checks, and canonical CBOR roundtrip
//! regression tests for `id_events::idset`.

use id_core::waiting::AuthorKey;
use id_events::idset::{
    Entry, Excludes, MAX_BODY_BYTES, MAX_ENTRIES, MAX_SCOPE_BYTES, MAX_VIEW_FRONTIER, RESCIND_KIND,
    VERSION, VIEW_KIND, WRITER_KIND, WriterSet, decode_writer_body, encode_writer_body,
    is_rescind_kind, is_view_kind, is_writer_kind,
};

#[test]
fn idset_kind_predicates_and_scale_constants_match_contract() {
    assert_eq!(VERSION, 1);
    assert_eq!(MAX_BODY_BYTES, 1024 * 1024);
    assert_eq!(MAX_ENTRIES, 4096);
    assert_eq!(MAX_SCOPE_BYTES, 512);
    assert_eq!(MAX_VIEW_FRONTIER, 4096);

    assert!(is_writer_kind(WRITER_KIND));
    assert!(!is_writer_kind(RESCIND_KIND));
    assert!(is_rescind_kind(RESCIND_KIND));
    assert!(!is_rescind_kind(VIEW_KIND));
    assert!(is_view_kind(VIEW_KIND));
    assert!(!is_view_kind(WRITER_KIND));
}

#[test]
fn scoped_writer_set_roundtrips_canonical_cbor_and_rejects_mismatched_id() {
    let owner: AuthorKey = [0x2a; 32];
    let peer: AuthorKey = [0x7f; 32];
    let purpose = "fleet-sync-writers";
    let derived = WriterSet::derive_set_id(&owner, purpose);

    let set = WriterSet {
        set_id: derived,
        version: 1,
        owner,
        scope: Some(String::from(purpose)),
        entries: vec![
            Entry::Key {
                author: peer,
                include_history: true,
            },
            Entry::Public {
                include_history: false,
            },
        ],
        excludes: Excludes(vec![Entry::Key {
            author: [0x99; 32],
            include_history: false,
        }]),
    };

    assert!(set.check().is_ok());
    assert!(set.entries[0].include_history());
    assert!(!set.entries[1].include_history());

    let encoded = encode_writer_body(&set);
    assert!(encoded.is_ok());
    let bytes = encoded.unwrap_or_default();
    assert!(!bytes.is_empty());
    assert!(bytes.len() <= MAX_BODY_BYTES);

    let decoded = decode_writer_body(&bytes);
    assert_eq!(decoded.ok(), Some(set));

    // Mismatched set_id for a scoped set must be rejected by both check and encode.
    let mut bad_id = WriterSet {
        set_id: WriterSet::derive_set_id(&owner, "other-purpose"),
        version: 1,
        owner,
        scope: Some(String::from(purpose)),
        entries: Vec::new(),
        excludes: Excludes(Vec::new()),
    };
    assert!(bad_id.check().is_err());
    assert!(encode_writer_body(&bad_id).is_err());

    // Oversized scope exceeding MAX_SCOPE_BYTES must be rejected.
    let huge_scope = "s".repeat(MAX_SCOPE_BYTES + 1);
    bad_id.set_id = WriterSet::derive_set_id(&owner, &huge_scope);
    bad_id.scope = Some(huge_scope);
    assert!(bad_id.check().is_err());
}

#[test]
fn writer_set_rejects_entries_exceeding_max_entries_limit() {
    let owner: AuthorKey = [0x11; 32];
    let entries = vec![
        Entry::Public {
            include_history: false,
        };
        MAX_ENTRIES + 1
    ];
    let oversized = WriterSet {
        set_id: WriterSet::derive_set_id(&owner, "bulk"),
        version: 2,
        owner,
        scope: Some(String::from("bulk")),
        entries,
        excludes: Excludes(Vec::new()),
    };
    assert!(oversized.check().is_err());
    assert!(encode_writer_body(&oversized).is_err());
}
