use idp_provider::capnproto_limits_lint::{
    CapnProtoRule, DEFAULT_TRAVERSAL_LIMIT_WORDS, ReaderSnapshot, lint,
};

fn r(path: &str, trav: Option<u64>, nest: Option<u32>, aligned: bool) -> ReaderSnapshot {
    ReaderSnapshot {
        path: path.into(),
        traversal_limit_words: trav,
        nesting_limit: nest,
        framing_word_aligned: aligned,
    }
}

fn rules(fs: &[idp_provider::capnproto_limits_lint::CapnProtoFinding]) -> Vec<CapnProtoRule> {
    fs.iter().map(|f| f.rule).collect()
}

#[test]
fn fully_configured_reader_is_quiet() {
    let rs = vec![r("src/reader.rs", Some(1_000_000), Some(32), true)];
    assert!(lint(&rs).is_empty());
}

#[test]
fn default_limits_fire_both_rules() {
    let rs = vec![r("src/reader.rs", None, None, true)];
    assert_eq!(
        rules(&lint(&rs)),
        vec![
            CapnProtoRule::DefaultTraversalLimit,
            CapnProtoRule::DefaultNestingLimit
        ]
    );
}

#[test]
fn excessive_traversal_limit_fires() {
    let rs = vec![r(
        "src/reader.rs",
        Some(DEFAULT_TRAVERSAL_LIMIT_WORDS + 1),
        Some(64),
        true,
    )];
    assert_eq!(
        rules(&lint(&rs)),
        vec![CapnProtoRule::ExcessiveTraversalLimit]
    );
}

#[test]
fn traversal_at_default_explicitly_is_quiet_for_excessive() {
    // Explicitly setting the default value is a
    // configuration (not a reliance on the default);
    // only exceeding it fires.
    let rs = vec![r(
        "src/reader.rs",
        Some(DEFAULT_TRAVERSAL_LIMIT_WORDS),
        Some(64),
        true,
    )];
    assert!(lint(&rs).is_empty());
}

#[test]
fn unaligned_framing_fires() {
    let rs = vec![r("src/reader.rs", Some(1024), Some(16), false)];
    assert_eq!(rules(&lint(&rs)), vec![CapnProtoRule::UnalignedFraming]);
}

#[test]
fn findings_follow_reader_order() {
    let rs = vec![
        r("src/a.rs", None, Some(16), true),
        r("src/b.rs", Some(1024), None, true),
    ];
    let fs = lint(&rs);
    assert_eq!(fs.len(), 2);
    assert_eq!(fs[0].subject, "src/a.rs");
    assert_eq!(fs[1].subject, "src/b.rs");
}
