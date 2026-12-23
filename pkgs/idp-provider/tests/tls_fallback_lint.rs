use idp_provider::tls_fallback_lint::{TlsFallbackRule, TlsPool, TlsVersion, lint_tls_pool};

fn p(name: &str, versions: &[TlsVersion], scsv: bool) -> TlsPool {
    TlsPool {
        name: name.into(),
        enabled_versions: versions.to_vec(),
        scsv_enforced: scsv,
    }
}

#[test]
fn compliant_pool_passes() {
    assert!(lint_tls_pool(&p("edge", &[TlsVersion::Tls12, TlsVersion::Tls13], true)).is_empty());
}

#[test]
fn tls10_is_flagged() {
    let f = lint_tls_pool(&p("legacy", &[TlsVersion::Tls10, TlsVersion::Tls12], true));
    assert!(
        f.iter()
            .any(|x| x.rule == TlsFallbackRule::LegacyVersionEnabled)
    );
}

#[test]
fn tls11_is_flagged() {
    let f = lint_tls_pool(&p("legacy", &[TlsVersion::Tls11], false));
    assert!(
        f.iter()
            .any(|x| x.rule == TlsFallbackRule::LegacyVersionEnabled)
    );
}

#[test]
fn downgrade_surface_without_scsv_is_flagged() {
    let f = lint_tls_pool(&p("edge", &[TlsVersion::Tls12, TlsVersion::Tls13], false));
    assert!(f.iter().any(|x| x.rule == TlsFallbackRule::ScsvNotEnforced));
}

#[test]
fn single_modern_version_needs_no_scsv() {
    assert!(lint_tls_pool(&p("strict", &[TlsVersion::Tls13], false)).is_empty());
    assert!(lint_tls_pool(&p("empty", &[], false)).is_empty());
}
