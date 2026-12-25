use idp_provider::postgres_fdw_lint::{FdwRule, ForeignServer, ForeignTable, lint};

fn server(name: &str, options: &[(&str, &str)], cross_region: bool) -> ForeignServer {
    ForeignServer {
        name: name.into(),
        options: options
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        cross_region,
    }
}

fn table(name: &str, server: &str, options: &[(&str, &str)]) -> ForeignTable {
    ForeignTable {
        name: name.into(),
        server: server.into(),
        options: options
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

fn rules(findings: &[idp_provider::postgres_fdw_lint::FdwFinding]) -> Vec<FdwRule> {
    findings.iter().map(|f| f.rule).collect()
}

#[test]
fn covered_local_estimate_table_is_quiet() {
    let servers = vec![server("s1", &[("use_remote_estimate", "false")], false)];
    let tables = vec![table("t1", "s1", &[])];
    assert!(lint(&servers, &tables, &["s1/t1"]).is_empty());
}

#[test]
fn uncovered_local_estimate_table_is_flagged_and_named() {
    // Acceptance criterion 1 + 3: the lint reports the table lacking
    // scheduled ANALYZE coverage and names server/table.
    let servers = vec![server("s1", &[("use_remote_estimate", "false")], false)];
    let tables = vec![table("orders", "s1", &[])];
    let findings = lint(&servers, &tables, &[]);
    assert_eq!(rules(&findings), vec![FdwRule::AnalyzeCoverageMissing]);
    assert_eq!(findings[0].subject, "s1/orders");
    assert!(findings[0].detail.contains("ANALYZE"));
}

#[test]
fn default_use_remote_estimate_is_local() {
    // postgres_fdw defaults use_remote_estimate to false, so an
    // optionless server still needs ANALYZE coverage.
    let servers = vec![server("s1", &[], false)];
    let tables = vec![table("t1", "s1", &[])];
    assert_eq!(
        rules(&lint(&servers, &tables, &[])),
        vec![FdwRule::AnalyzeCoverageMissing]
    );
}

#[test]
fn remote_estimate_table_needs_no_analyze() {
    let servers = vec![server("s1", &[("use_remote_estimate", "true")], false)];
    let tables = vec![table("t1", "s1", &[])];
    assert!(lint(&servers, &tables, &[]).is_empty());
}

#[test]
fn table_option_overrides_server_option() {
    let servers = vec![server("s1", &[("use_remote_estimate", "false")], false)];
    let tables = vec![table("t1", "s1", &[("use_remote_estimate", "true")])];
    assert!(lint(&servers, &tables, &[]).is_empty());
}

#[test]
fn cross_region_unset_tuning_is_flagged() {
    // Acceptance criterion 2: unset fetch_size / batch_size on a
    // cross-region server.
    let servers = vec![server("remote", &[("use_remote_estimate", "true")], true)];
    let findings = lint(&servers, &[], &[]);
    assert_eq!(
        rules(&findings),
        vec![FdwRule::FetchSizeUnset, FdwRule::BatchSizeUnset]
    );
}

#[test]
fn cross_region_default_tuning_is_flagged() {
    let servers = vec![server(
        "remote",
        &[("fetch_size", "10000"), ("batch_size", "1000")],
        true,
    )];
    let findings = lint(&servers, &[], &[]);
    assert_eq!(
        rules(&findings),
        vec![FdwRule::FetchSizeDefault, FdwRule::BatchSizeDefault]
    );
}

#[test]
fn cross_region_explicit_tuning_is_quiet_and_invalid_is_flagged() {
    let servers = vec![server(
        "remote",
        &[("fetch_size", "50000"), ("batch_size", "5000")],
        true,
    )];
    assert!(lint(&servers, &[], &[]).is_empty());
    let bad = vec![server("remote", &[("fetch_size", "lots")], true)];
    let findings = lint(&bad, &[], &[]);
    assert!(rules(&findings).contains(&FdwRule::TuningValueInvalid));
    assert!(rules(&findings).contains(&FdwRule::BatchSizeUnset));
}

#[test]
fn same_region_server_needs_no_explicit_tuning() {
    let servers = vec![server("local", &[("use_remote_estimate", "true")], false)];
    assert!(lint(&servers, &[], &[]).is_empty());
}
