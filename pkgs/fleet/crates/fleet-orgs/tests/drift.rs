//! Offline drift tests: a fake GitHub and fake App JWTs. No network.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_orgs::cli::parse_drift_args;
use fleet_orgs::drift::{Drift, compare, drift, render_json, render_text};
use fleet_orgs::sync::{AppJwt, AppMeta, GitHubApi, Installation};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn meta(slug: &str, perms: Value) -> AppMeta {
    AppMeta {
        slug: slug.into(),
        app_id: 1,
        name: slug.into(),
        owner: "developing-today".into(),
        permissions: perms,
        events: json!([]),
    }
}

fn inst(id: i64, login: &str, perms: Value) -> Installation {
    Installation {
        installation_id: id,
        account_login: login.into(),
        account_type: "Organization".into(),
        repository_selection: "all".into(),
        permissions: perms,
    }
}

struct Fake(BTreeMap<String, (AppMeta, Vec<Installation>)>);

impl GitHubApi for Fake {
    fn app(&self, jwt: &str) -> Result<AppMeta, String> {
        self.0
            .get(jwt)
            .map(|(m, _)| m.clone())
            .ok_or("no app".into())
    }
    fn installations(&self, jwt: &str) -> Result<Vec<Installation>, String> {
        self.0
            .get(jwt)
            .map(|(_, i)| i.clone())
            .ok_or("no app".into())
    }
}

struct Jwts;
impl AppJwt for Jwts {
    fn jwt(&self, app: &str) -> Result<String, String> {
        if app == "broken" {
            return Err("app key secret for broken unresolved".into());
        }
        Ok(format!("jwt-{app}"))
    }
}

#[test]
fn matching_grant_is_not_drift() {
    let m = meta("app", json!({"contents": "write", "issues": "read"}));
    let i = inst(7, "acme", json!({"issues": "read", "contents": "write"}));
    assert_eq!(compare(&m, &i), None);
}

#[test]
fn missing_extra_and_changed_are_named() {
    let m = meta(
        "app",
        json!({"contents": "write", "issues": "write", "actions": "read"}),
    );
    let i = inst(
        42,
        "acme",
        json!({"contents": "write", "issues": "read", "metadata": "read"}),
    );
    let d = compare(&m, &i).unwrap();
    assert_eq!(
        d,
        Drift {
            app: "app".into(),
            account_login: "acme".into(),
            installation_id: 42,
            missing: vec![("actions".into(), "read".into())],
            extra: vec![("metadata".into(), "read".into())],
            changed: vec![("issues".into(), "write".into(), "read".into())],
        }
    );
    let text = render_text(&[d.clone()]);
    assert!(text.contains("drift app acme installation 42"), "{text}");
    assert!(text.contains("missing actions=read"), "{text}");
    assert!(text.contains("issues read (declared write)"), "{text}");
    assert!(text.contains("extra metadata=read"), "{text}");
    let j = render_json(&[d]);
    assert_eq!(j["drift"][0]["installation_id"], 42);
    assert_eq!(j["drift"][0]["changed"][0]["granted"], "read");
}

#[test]
fn drift_reads_every_app_and_filters_by_org() {
    let mut apps = BTreeMap::new();
    apps.insert(
        "jwt-app".to_string(),
        (
            meta("app", json!({"contents": "write"})),
            vec![
                inst(1, "acme", json!({"contents": "write"})),
                inst(2, "Globex", json!({"contents": "read"})),
            ],
        ),
    );
    apps.insert(
        "jwt-backup".to_string(),
        (
            meta("backup", json!({"administration": "read"})),
            vec![inst(3, "globex", json!({}))],
        ),
    );
    let gh = Fake(apps);
    let all = drift(&gh, &Jwts, &["app", "backup"], None).unwrap();
    let ids: Vec<i64> = all.iter().map(|d| d.installation_id).collect();
    assert_eq!(ids, vec![2, 3]);
    let only = drift(&gh, &Jwts, &["app", "backup"], Some("GLOBEX")).unwrap();
    assert_eq!(only.len(), 2);
    let acme = drift(&gh, &Jwts, &["app", "backup"], Some("acme")).unwrap();
    assert!(acme.is_empty());
    assert!(render_text(&acme).starts_with("no drift"));
}

#[test]
fn an_unreadable_app_fails_instead_of_reporting_clean() {
    let gh = Fake(BTreeMap::new());
    let err = drift(&gh, &Jwts, &["broken"], None).unwrap_err();
    assert!(err.contains("broken"), "{err}");
}

#[test]
fn drift_args_parse_and_refuse_permission() {
    let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        parse_drift_args(&args(&[
            "--drift", "--app", "backup", "--org", "acme", "--json"
        ]))
        .unwrap(),
        (Some("backup".into()), Some("acme".into()), true)
    );
    assert!(parse_drift_args(&args(&["--drift", "--permission", "issues"])).is_err());
    assert!(parse_drift_args(&args(&["--drift", "--app", "nope"])).is_err());
    assert!(parse_drift_args(&args(&["--drift", "--bogus"])).is_err());
}
