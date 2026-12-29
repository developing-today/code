use idp_provider::record_size_limit_lint::{
    ExtensionProfile, MAX_RECORD_SIZE_LIMIT, MIN_RECORD_SIZE_LIMIT, RecordSizeRule, lint,
};

fn profile(
    name: &str,
    mfl: Option<u16>,
    rsl: Option<u16>,
    tls13: bool,
    inner: Option<usize>,
) -> ExtensionProfile {
    ExtensionProfile {
        name: name.into(),
        max_fragment_length: mfl,
        record_size_limit: rsl,
        tls13,
        max_inner_plaintext: inner,
    }
}

fn rules(fs: &[idp_provider::record_size_limit_lint::RecordSizeFinding]) -> Vec<RecordSizeRule> {
    fs.iter().map(|f| f.rule).collect()
}

#[test]
fn compliant_profile_is_quiet() {
    let ps = vec![profile("api", None, Some(16384), true, Some(16385))];
    assert!(lint(&ps).is_empty());
}

#[test]
fn max_fragment_length_fires() {
    let ps = vec![profile("legacy", Some(1024), None, false, None)];
    assert_eq!(
        rules(&lint(&ps)),
        vec![RecordSizeRule::MaxFragmentLengthUsed]
    );
}

#[test]
fn below_minimum_fires_and_minimum_is_quiet() {
    let ps = vec![
        profile("low", None, Some(MIN_RECORD_SIZE_LIMIT - 1), false, None),
        profile("edge", None, Some(MIN_RECORD_SIZE_LIMIT), false, None),
    ];
    assert_eq!(
        rules(&lint(&ps)),
        vec![RecordSizeRule::RecordSizeLimitBelowMinimum]
    );
}

#[test]
fn above_maximum_fires_and_maximum_is_quiet() {
    let ps = vec![
        profile("edge", None, Some(MAX_RECORD_SIZE_LIMIT), true, None),
        profile("over", None, Some(MAX_RECORD_SIZE_LIMIT + 1), true, None),
    ];
    assert_eq!(
        rules(&lint(&ps)),
        vec![RecordSizeRule::RecordSizeLimitExceedsMaximum]
    );
}

#[test]
fn tls13_inner_plaintext_overflow_fires() {
    let ps = vec![profile("api", None, Some(16384), true, Some(16386))];
    assert_eq!(
        rules(&lint(&ps)),
        vec![RecordSizeRule::InnerPlaintextExceedsMaximum]
    );
}

#[test]
fn tls12_inner_plaintext_is_not_bound_by_the_tls13_rule() {
    let ps = vec![profile("legacy", None, Some(4096), false, Some(65536))];
    assert!(lint(&ps).is_empty());
}

#[test]
fn no_extensions_configured_is_quiet() {
    let ps = vec![profile("plain", None, None, true, None)];
    assert!(lint(&ps).is_empty());
}
