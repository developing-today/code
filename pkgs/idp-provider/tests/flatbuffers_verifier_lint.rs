use idp_provider::flatbuffers_verifier_lint::{
    FbsStructSnapshot, FlatBufferUseSnapshot, FlatBuffersRule, is_unchecked_accessor, lint,
    lint_structs,
};

fn u(
    path: &str,
    untrusted: bool,
    accessor: &str,
    verifier: bool,
    depth: Option<usize>,
    tables: Option<usize>,
) -> FlatBufferUseSnapshot {
    FlatBufferUseSnapshot {
        path: path.into(),
        source_untrusted: untrusted,
        root_accessor: accessor.into(),
        verifier_run: verifier,
        verifier_max_depth: depth,
        verifier_max_tables: tables,
        hashes_raw_bytes: false,
        payload_canonical: false,
    }
}

fn rules(
    fs: &[idp_provider::flatbuffers_verifier_lint::FlatBuffersFinding],
) -> Vec<FlatBuffersRule> {
    fs.iter().map(|f| f.rule).collect()
}

#[test]
fn unchecked_root_on_untrusted_fires() {
    let us = vec![u(
        "src/ipc.rs",
        true,
        "root_as_message_unchecked",
        false,
        None,
        None,
    )];
    assert_eq!(
        rules(&lint(&us)),
        vec![FlatBuffersRule::UncheckedRootOnUntrusted]
    );
}

#[test]
fn checked_root_without_verifier_on_untrusted_fires() {
    let us = vec![u("src/ipc.rs", true, "root_as_message", false, None, None)];
    assert_eq!(
        rules(&lint(&us)),
        vec![FlatBuffersRule::UncheckedRootOnUntrusted]
    );
}

#[test]
fn verified_bounded_root_on_untrusted_is_quiet() {
    let us = vec![u(
        "src/ipc.rs",
        true,
        "root_as_message",
        true,
        Some(64),
        Some(1000),
    )];
    assert!(lint(&us).is_empty());
}

#[test]
fn verified_unbounded_root_on_untrusted_fires_limits_rule() {
    let us = vec![u(
        "src/ipc.rs",
        true,
        "root_as_message",
        true,
        Some(64),
        None,
    )];
    assert_eq!(
        rules(&lint(&us)),
        vec![FlatBuffersRule::UnboundedVerifierLimits]
    );
}

#[test]
fn unchecked_root_on_trusted_buffer_is_quiet() {
    let us = vec![u(
        "src/local.rs",
        false,
        "root_as_message_unchecked",
        false,
        None,
        None,
    )];
    assert!(lint(&us).is_empty());
}

#[test]
fn raw_hash_of_noncanonical_payload_fires() {
    let mut s = u(
        "src/hash.rs",
        false,
        "root_as_message",
        true,
        Some(1),
        Some(1),
    );
    s.hashes_raw_bytes = true;
    s.payload_canonical = false;
    assert_eq!(
        rules(&lint(&[s])),
        vec![FlatBuffersRule::RawHashOfNonCanonicalPayload]
    );
    let mut c = u(
        "src/hash.rs",
        false,
        "root_as_message",
        true,
        Some(1),
        Some(1),
    );
    c.hashes_raw_bytes = true;
    c.payload_canonical = true;
    assert!(lint(&[c]).is_empty());
}

#[test]
fn struct_remove_or_reorder_fires_append_is_quiet() {
    let ss = vec![
        FbsStructSnapshot {
            name: "Point".into(),
            removed_field: true,
            reordered_fields: false,
            appended_field: false,
        },
        FbsStructSnapshot {
            name: "Size".into(),
            removed_field: false,
            reordered_fields: false,
            appended_field: true,
        },
    ];
    let fs = lint_structs(&ss);
    assert_eq!(fs.len(), 1);
    assert_eq!(fs[0].rule, FlatBuffersRule::BreakingStructLayoutChange);
    assert!(is_unchecked_accessor("root_as_table_unchecked"));
    assert!(!is_unchecked_accessor("root_as_table"));
}
