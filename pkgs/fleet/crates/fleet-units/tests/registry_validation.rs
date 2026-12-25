//! Integration tests for `deploy-units/v1` registry validation and
//! `deploy-records/v1` parsing.
//!
//! Oracle: `validator-rejects` and `records-validation`.

use fleet_units::model::{
    ArtifactSpec, BuildSpec, Defaults, DestinationSpec, Exclusion, MigrationSpec, REGISTRY_SCHEMA,
    Records, Registry, SharedAffects, SharedSet, TagSpec, TestSpec, Unit, UnitKind, UnmappedPolicy,
    UnmappedScope, VerifySpec,
};
use fleet_units::validate::validate_registry;
use std::collections::BTreeMap;

fn base_unit(id: &str) -> Unit {
    Unit {
        id: id.to_string(),
        kind: UnitKind::Worker,
        owner: "test".to_string(),
        paths: vec![format!("p/{id}/**")],
        excludes: vec![],
        keep_ignored: vec![],
        mirror_files: vec![],
        depends_on: vec![],
        uses_shared: vec![],
        lockfiles: vec![],
        tooling: vec![],
        iac_inputs: vec![],
        build: BuildSpec {
            tool: "wrangler".to_string(),
            target: None,
            remote_only: true,
        },
        test: TestSpec {
            suite: None,
            registry: None,
        },
        artifact: ArtifactSpec {
            artifact_type: "worker-version".to_string(),
            name: id.to_string(),
            identity: "sha256".to_string(),
        },
        destination: DestinationSpec {
            class: "cloudflare-worker".to_string(),
            environment: Some("production".to_string()),
            channel: None,
            serialize_key: format!("{id}/production"),
        },
        verify: VerifySpec {
            kind: "none".to_string(),
            url: None,
            expect: None,
        },
        tags: TagSpec {
            prefix: id.to_string(),
            legacy_ignore: vec![],
        },
        migration: MigrationSpec {
            status: "not-started".to_string(),
            issue: None,
            exclusion_reason: None,
        },
        workflows: vec![],
        services_nix_target: None,
        live_resources: vec![],
    }
}

fn base_registry(units: Vec<Unit>) -> Registry {
    Registry {
        schema: REGISTRY_SCHEMA.to_string(),
        map_version: 1,
        defaults: Defaults {
            unmapped_policy: UnmappedPolicy::Conservative,
            unmapped_scope: UnmappedScope::All,
            ignored_globs: vec!["**/*.md".to_string()],
            bot_globs: vec!["bot/**".to_string()],
            mirror_files: vec![],
        },
        shared: BTreeMap::new(),
        units,
        exclusions: vec![],
        classified_paths: vec![],
    }
}

#[test]
fn validator_accepts_minimal_dag_and_orders_deps_first() {
    let mut b = base_unit("b");
    b.depends_on = vec!["a".to_string()];
    let mut c = base_unit("c");
    c.depends_on = vec!["b".to_string()];
    let a = base_unit("a");
    let reg = base_registry(vec![c, b, a]);
    let v = validate_registry(&reg).expect("valid DAG");
    assert_eq!(v.topo_order, vec!["a", "b", "c"]);
}

#[test]
fn validator_rejects_cycles_and_names_cycle() {
    let mut a = base_unit("a");
    a.depends_on = vec!["c".to_string()];
    let mut b = base_unit("b");
    b.depends_on = vec!["a".to_string()];
    let mut c = base_unit("c");
    c.depends_on = vec!["b".to_string()];
    let reg = base_registry(vec![a, b, c]);
    let errs = validate_registry(&reg).expect_err("must reject cycle");
    assert!(errs.iter().any(|e| e.code == "dependency-cycle"));
    assert!(errs.iter().any(|e| e.message.contains("->")));
}

#[test]
fn validator_rejects_duplicates_dangling_and_bad_ids() {
    let mut a = base_unit("a");
    a.depends_on = vec!["missing".to_string()];
    a.uses_shared = vec!["nope".to_string()];
    let a_dup = base_unit("a");
    let bad = base_unit("Bad_ID");
    let mut empty = base_unit("empty");
    empty.paths = vec![];
    let mut reg = base_registry(vec![a, a_dup, bad, empty]);
    reg.exclusions.push(Exclusion {
        id: "a".to_string(),
        reason: "conflict".to_string(),
        paths: vec![],
        review_by: None,
    });
    let errs = validate_registry(&reg).expect_err("must reject");
    let codes: Vec<&str> = errs.iter().map(|e| e.code).collect();
    assert!(codes.contains(&"duplicate-unit-id"));
    assert!(codes.contains(&"dangling-dependency"));
    assert!(codes.contains(&"dangling-shared"));
    assert!(codes.contains(&"invalid-unit-id"));
    assert!(codes.contains(&"empty-paths"));
    assert!(codes.contains(&"exclusion-conflicts-unit"));
}

#[test]
fn validator_rejects_bad_shared_and_globs() {
    let mut reg = base_registry(vec![base_unit("a")]);
    reg.shared.insert(
        "bad".to_string(),
        SharedSet {
            globs: vec!["/leading".to_string()],
            explain: "x".to_string(),
            affects: SharedAffects::Users,
        },
    );
    let errs = validate_registry(&reg).expect_err("must reject bad glob");
    assert!(errs.iter().any(|e| e.code == "invalid-glob"));
}

#[test]
fn registry_rejects_unknown_field_and_wrong_schema() {
    let raw = r#"{"schema":"deploy-units/v99","map_version":1,"defaults":{"unmapped_policy":"block"},"shared":{},"units":[]}"#;
    assert!(Registry::from_json_str(raw).is_err());

    let extra = r#"{"schema":"deploy-units/v1","map_version":1,"extra_typo":true,"defaults":{"unmapped_policy":"block"},"shared":{},"units":[]}"#;
    assert!(Registry::from_json_str(extra).is_err());
}

#[test]
fn records_rejects_wrong_schema_duplicate_keys_and_bad_sha() {
    let wrong = r#"{"schema":"deploy-records/v2","units":{}}"#;
    assert!(Records::from_json_str(wrong).is_err());

    let dup = r#"{"schema":"deploy-records/v1","units":{"a":{},"a":{}}}"#;
    assert!(Records::from_json_str(dup).is_err());

    let bad_sha =
        r#"{"schema":"deploy-records/v1","units":{"a":{"last_released":{"sha":"main"}}}}"#;
    assert!(Records::from_json_str(bad_sha).is_err());

    let valid = r#"{"schema":"deploy-records/v1","units":{"a":{"last_released":{"sha":"d11a847846300854ebb922824b6f9f4277833e30","input_hash":"sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","extra_future_field":123}}}}"#;
    let parsed = Records::from_json_str(valid).expect("valid forward-compatible records");
    assert!(parsed.units.contains_key("a"));
}
