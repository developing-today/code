use idp_provider::expect_continue_policy::{ExpectConfig, ExpectRule, audit, audit_all};

fn cfg(
    name: &str,
    sends: bool,
    wait: Option<u64>,
    retry: bool,
    drops: bool,
    fwd: bool,
) -> ExpectConfig {
    ExpectConfig {
        name: name.into(),
        sends_expect: sends,
        wait_timeout_ms: wait,
        retries_after_417: retry,
        retry_drops_expect: drops,
        forwards_interim_1xx: fwd,
    }
}

fn rules(c: &ExpectConfig) -> Vec<ExpectRule> {
    audit(c).iter().map(|f| f.rule).collect()
}

#[test]
fn compliant_client_is_quiet() {
    assert!(audit(&cfg("ok", true, Some(1_000), true, true, true)).is_empty());
}

#[test]
fn unbounded_wait_fires() {
    assert_eq!(
        rules(&cfg("stall", true, None, true, true, true)),
        vec![ExpectRule::UnboundedWait]
    );
}

#[test]
fn excessive_wait_fires_but_boundary_is_quiet() {
    assert_eq!(
        rules(&cfg("slow", true, Some(60_000), true, true, true)),
        vec![ExpectRule::ExcessiveWait]
    );
    assert!(audit(&cfg("edge", true, Some(30_000), true, true, true)).is_empty());
}

#[test]
fn retry_keeping_expect_fires() {
    assert_eq!(
        rules(&cfg("stubborn", true, Some(500), true, false, true)),
        vec![ExpectRule::RetryKeepsExpect]
    );
}

#[test]
fn no_retry_after_417_fires() {
    assert_eq!(
        rules(&cfg("fatal", true, Some(500), false, false, true)),
        vec![ExpectRule::NoRetryAfter417]
    );
}

#[test]
fn swallowed_1xx_fires_even_without_expect() {
    assert_eq!(
        rules(&cfg("proxy", false, None, false, false, false)),
        vec![ExpectRule::Interim1xxSwallowed]
    );
}

#[test]
fn non_expect_client_is_otherwise_quiet() {
    assert!(audit(&cfg("plain", false, None, false, false, true)).is_empty());
}

#[test]
fn audit_all_preserves_order() {
    let fs = audit_all(&[
        cfg("a", true, None, true, true, true),
        cfg("b", false, None, false, false, false),
    ]);
    assert_eq!(fs.len(), 2);
    assert_eq!(fs[0].subject, "a");
    assert_eq!(fs[1].subject, "b");
}
