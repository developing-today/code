use idp_provider::cargo_publish_hygiene_lint::{
    CrateSnapshot, PublishRule, WorkflowSnapshot, lint,
};

fn krate(name: &str, internal: bool, publish: Option<&str>) -> CrateSnapshot {
    CrateSnapshot {
        name: name.into(),
        internal,
        publish: publish.map(str::to_string),
    }
}

fn flow(name: &str, contents: &str, release: bool) -> WorkflowSnapshot {
    WorkflowSnapshot {
        name: name.into(),
        contents: contents.into(),
        release,
    }
}

fn rules(fs: &[idp_provider::cargo_publish_hygiene_lint::PublishFinding]) -> Vec<PublishRule> {
    fs.iter().map(|f| f.rule).collect()
}

#[test]
fn internal_crate_with_publish_false_is_quiet() {
    let cs = vec![krate("idp-provider", true, Some("false"))];
    assert!(lint(&cs, &[]).is_empty());
}

#[test]
fn internal_crate_without_publish_key_fires() {
    let cs = vec![krate("idp-provider", true, None)];
    assert_eq!(
        rules(&lint(&cs, &[])),
        vec![PublishRule::InternalCrateNotPublishFalse]
    );
}

#[test]
fn internal_crate_with_registry_publish_fires() {
    let cs = vec![krate("idp-provider", true, Some("crates-io"))];
    assert_eq!(
        rules(&lint(&cs, &[])),
        vec![PublishRule::InternalCrateNotPublishFalse]
    );
}

#[test]
fn public_crate_without_publish_key_is_quiet() {
    let cs = vec![krate("public-lib", false, None)];
    assert!(lint(&cs, &[]).is_empty());
}

#[test]
fn no_verify_and_allow_dirty_fire() {
    let ws = vec![flow(
        "release.yml",
        "run: cargo publish --dry-run\nrun: cargo publish --no-verify --allow-dirty\n",
        true,
    )];
    assert_eq!(
        rules(&lint(&[], &ws)),
        vec![
            PublishRule::ForbiddenNoVerify,
            PublishRule::ForbiddenAllowDirty
        ]
    );
}

#[test]
fn publish_without_dry_run_fires() {
    let ws = vec![flow("release.yml", "run: cargo publish\n", true)];
    assert_eq!(rules(&lint(&[], &ws)), vec![PublishRule::MissingDryRun]);
}

#[test]
fn dry_run_before_publish_is_quiet() {
    let ws = vec![flow(
        "release.yml",
        "run: cargo publish --dry-run\nrun: cargo publish\n",
        true,
    )];
    assert!(lint(&[], &ws).is_empty());
}

#[test]
fn non_release_workflow_is_ignored() {
    let ws = vec![flow("ci.yml", "run: cargo publish --no-verify\n", false)];
    assert!(lint(&[], &ws).is_empty());
}
