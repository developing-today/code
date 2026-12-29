use idp_provider::panic_abort_catch_unwind_lint::{
    PanicRule, ProfileSnapshot, SourceSnapshot, catch_unwind_effective, lint, release_aborts,
};

fn prof(profile: &str, panic: Option<&str>) -> ProfileSnapshot {
    ProfileSnapshot {
        profile: profile.into(),
        panic: panic.map(str::to_string),
    }
}

fn src(path: &str, test_code: bool, calls: usize) -> SourceSnapshot {
    SourceSnapshot {
        path: path.into(),
        test_code,
        catch_unwind_calls: calls,
    }
}

fn rules(fs: &[idp_provider::panic_abort_catch_unwind_lint::PanicFinding]) -> Vec<PanicRule> {
    fs.iter().map(|f| f.rule).collect()
}

#[test]
fn abort_release_with_catch_unwind_in_src_fires() {
    let ps = vec![prof("release", Some("abort"))];
    let ss = vec![src("src/api.rs", false, 2)];
    assert_eq!(
        rules(&lint(&ps, &ss)),
        vec![PanicRule::CatchUnwindUnderAbort]
    );
}

#[test]
fn unwind_release_with_catch_unwind_is_quiet() {
    let ps = vec![prof("release", Some("unwind"))];
    let ss = vec![src("src/api.rs", false, 1)];
    assert!(lint(&ps, &ss).is_empty());
}

#[test]
fn abort_release_with_catch_unwind_only_in_tests_is_quiet() {
    let ps = vec![prof("release", Some("abort"))];
    let ss = vec![src("tests/api.rs", true, 3), src("src/lib.rs", false, 0)];
    assert!(lint(&ps, &ss).is_empty());
}

#[test]
fn abort_in_dev_profile_only_is_quiet() {
    let ps = vec![prof("dev", Some("abort")), prof("release", Some("unwind"))];
    let ss = vec![src("src/api.rs", false, 1)];
    assert!(lint(&ps, &ss).is_empty());
    assert!(!release_aborts(&ps));
}

#[test]
fn no_panic_setting_is_quiet() {
    let ps = vec![prof("release", None)];
    let ss = vec![src("src/api.rs", false, 1)];
    assert!(lint(&ps, &ss).is_empty());
}

#[test]
fn effectiveness_helper_matches_strategy() {
    assert!(!catch_unwind_effective(Some("abort")));
    assert!(catch_unwind_effective(Some("unwind")));
    assert!(catch_unwind_effective(None));
    assert!(release_aborts(&[prof("release", Some("abort"))]));
}

#[test]
fn each_conflicting_file_fires_once_in_order() {
    let ps = vec![prof("release", Some("abort"))];
    let ss = vec![
        src("src/a.rs", false, 1),
        src("src/b.rs", false, 0),
        src("src/c.rs", false, 4),
    ];
    let fs = lint(&ps, &ss);
    assert_eq!(fs.len(), 2);
    assert_eq!(fs[0].subject, "src/a.rs");
    assert_eq!(fs[1].subject, "src/c.rs");
}
