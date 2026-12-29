//! One sync run: each App's own metadata and installations, written into
//! the registry. A run is recorded in `sync_runs` before any write and
//! closed as `ok` or `failed`; a failed App is never pruned.

use std::collections::HashSet;

use crate::schema::{
    FINISH_RUN, PRUNE_STALE, START_RUN, UPSERT_APP, UPSERT_INSTALLATION, UPSERT_ORG, migrate,
};
use crate::sql::Sql;
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq)]
pub struct AppMeta {
    pub slug: String,
    pub app_id: i64,
    pub name: String,
    pub owner: String,
    pub permissions: Value,
    pub events: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Installation {
    pub installation_id: i64,
    pub account_login: String,
    pub account_type: String,
    pub repository_selection: String,
    pub permissions: Value,
}

/// The App-scoped reads. The live client is [`crate::github::HttpGitHub`].
pub trait GitHubApi {
    fn app(&self, jwt: &str) -> Result<AppMeta, String>;
    fn installations(&self, jwt: &str) -> Result<Vec<Installation>, String>;
}

/// A short-lived App JWT for one App, named by its fleet slug.
pub trait AppJwt {
    fn jwt(&self, app: &str) -> Result<String, String>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct SyncReport {
    pub run_id: i64,
    /// `(app slug, installations written)` per App, in sync order.
    pub apps: Vec<(String, usize)>,
}

pub fn sync(
    db: &dyn Sql,
    gh: &dyn GitHubApi,
    jwts: &dyn AppJwt,
    apps: &[&str],
    clock: &dyn Fn() -> i64,
) -> Result<SyncReport, String> {
    migrate(db)?;
    let started_at = clock();
    let run_id = start_run(db, started_at)?;
    match sync_apps(db, gh, jwts, apps, clock, started_at, run_id) {
        Ok(report) => {
            let total: usize = report.apps.iter().map(|(_, n)| n).sum();
            let finished = clock().max(started_at);
            finish_run(db, run_id, finished, "ok", Some(total as i64), None)?;
            Ok(report)
        }
        Err(e) => {
            let finished = clock().max(started_at);
            finish_run(db, run_id, finished, "failed", None, Some(&e))?;
            Err(e)
        }
    }
}

fn validate_app_batch(
    meta: &AppMeta,
    installs: &[Installation],
    seen_slugs: &mut HashSet<String>,
) -> Result<(), String> {
    if meta.slug.trim().is_empty() {
        return Err("sync: app metadata has empty slug".to_string());
    }
    if meta.app_id <= 0 {
        return Err(format!(
            "sync: app '{}' has non-positive app_id {}",
            meta.slug, meta.app_id
        ));
    }
    if !seen_slugs.insert(meta.slug.clone()) {
        return Err(format!(
            "sync: duplicate app slug '{}' in single sync run",
            meta.slug
        ));
    }
    let mut seen_accounts: HashSet<&str> = HashSet::new();
    for inst in installs {
        if inst.installation_id <= 0 {
            return Err(format!(
                "sync: app '{}' has non-positive installation_id {}",
                meta.slug, inst.installation_id
            ));
        }
        if inst.account_login.trim().is_empty() {
            return Err(format!(
                "sync: app '{}' has installation {} with empty account_login",
                meta.slug, inst.installation_id
            ));
        }
        if !seen_accounts.insert(inst.account_login.as_str()) {
            return Err(format!(
                "sync: app '{}' returned duplicate installation for account '{}'",
                meta.slug, inst.account_login
            ));
        }
    }
    Ok(())
}

fn sync_apps(
    db: &dyn Sql,
    gh: &dyn GitHubApi,
    jwts: &dyn AppJwt,
    apps: &[&str],
    clock: &dyn Fn() -> i64,
    started_at: i64,
    run_id: i64,
) -> Result<SyncReport, String> {
    let mut report = SyncReport {
        run_id,
        apps: Vec::new(),
    };
    let mut seen_slugs: HashSet<String> = HashSet::new();
    for app in apps {
        let jwt = jwts.jwt(app)?;
        let meta = gh.app(&jwt)?;
        let installs = gh.installations(&jwt)?;
        validate_app_batch(&meta, &installs, &mut seen_slugs)?;
        let now = clock().max(started_at);
        write_app(db, &meta, now)?;
        for inst in &installs {
            write_installation(db, &meta.slug, inst, run_id, now)?;
        }
        db.execute(PRUNE_STALE, &[json!(meta.slug), json!(run_id)])?;
        report.apps.push((meta.slug, installs.len()));
    }
    Ok(report)
}

fn start_run(db: &dyn Sql, now: i64) -> Result<i64, String> {
    let rows = db.execute(START_RUN, &[json!(now)])?;
    rows.rows
        .first()
        .and_then(|r| r.first())
        .and_then(Value::as_i64)
        .ok_or_else(|| "sync_runs: no id returned".to_string())
}

fn finish_run(
    db: &dyn Sql,
    run_id: i64,
    finished: i64,
    status: &str,
    installations: Option<i64>,
    error: Option<&str>,
) -> Result<(), String> {
    db.execute(
        FINISH_RUN,
        &[
            json!(finished),
            json!(status),
            installations.map_or(Value::Null, Value::from),
            error.map_or(Value::Null, Value::from),
            json!(run_id),
        ],
    )?;
    Ok(())
}

fn write_app(db: &dyn Sql, meta: &AppMeta, now: i64) -> Result<(), String> {
    db.execute(
        UPSERT_APP,
        &[
            json!(meta.slug),
            json!(meta.app_id),
            json!(meta.name),
            json!(meta.owner),
            json!(meta.permissions.to_string()),
            json!(meta.events.to_string()),
            json!(now),
        ],
    )?;
    Ok(())
}

fn write_installation(
    db: &dyn Sql,
    app: &str,
    inst: &Installation,
    run_id: i64,
    now: i64,
) -> Result<(), String> {
    db.execute(
        UPSERT_INSTALLATION,
        &[
            json!(app),
            json!(inst.installation_id),
            json!(inst.account_login),
            json!(inst.account_type),
            json!(inst.repository_selection),
            json!(inst.permissions.to_string()),
            json!(run_id),
            json!(now),
        ],
    )?;
    if inst.account_type == "Organization" {
        db.execute(UPSERT_ORG, &[json!(inst.account_login), json!(now)])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::Rows;
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct MockSql {
        calls: RefCell<Vec<(String, Vec<Value>)>>,
    }

    impl Sql for MockSql {
        fn execute(&self, sql: &str, args: &[Value]) -> Result<Rows, String> {
            self.calls
                .borrow_mut()
                .push((sql.to_string(), args.to_vec()));
            if sql == START_RUN {
                return Ok(Rows {
                    rows: vec![vec![json!(42)]],
                });
            }
            Ok(Rows { rows: Vec::new() })
        }
    }

    struct MockJwts;
    impl AppJwt for MockJwts {
        fn jwt(&self, app: &str) -> Result<String, String> {
            Ok(app.to_string())
        }
    }

    struct MockGh {
        entries: BTreeMap<String, (AppMeta, Vec<Installation>)>,
    }

    impl GitHubApi for MockGh {
        fn app(&self, jwt: &str) -> Result<AppMeta, String> {
            self.entries
                .get(jwt)
                .map(|(m, _)| m.clone())
                .ok_or_else(|| format!("missing app {jwt}"))
        }

        fn installations(&self, jwt: &str) -> Result<Vec<Installation>, String> {
            self.entries
                .get(jwt)
                .map(|(_, i)| i.clone())
                .ok_or_else(|| format!("missing installs {jwt}"))
        }
    }

    fn sample_meta(slug: &str, app_id: i64) -> AppMeta {
        AppMeta {
            slug: slug.to_string(),
            app_id,
            name: slug.to_string(),
            owner: "developing-today".to_string(),
            permissions: json!({}),
            events: json!([]),
        }
    }

    fn sample_inst(id: i64, login: &str) -> Installation {
        Installation {
            installation_id: id,
            account_login: login.to_string(),
            account_type: "Organization".to_string(),
            repository_selection: "all".to_string(),
            permissions: json!({}),
        }
    }

    #[test]
    fn sync_rejects_duplicate_app_slug_before_second_prune() {
        let mut entries = BTreeMap::new();
        entries.insert(
            "primary".to_string(),
            (sample_meta("fleet-app", 10), vec![sample_inst(1, "acme")]),
        );
        entries.insert(
            "replayed".to_string(),
            (sample_meta("fleet-app", 10), vec![sample_inst(2, "beta")]),
        );
        let gh = MockGh { entries };
        let db = MockSql::default();
        let err = sync(&db, &gh, &MockJwts, &["primary", "replayed"], &|| {
            1_700_000_000
        })
        .expect_err("duplicate slug in one run must fail closed");
        assert!(err.contains("duplicate app slug 'fleet-app'"), "{err}");
        let prune_count = db
            .calls
            .borrow()
            .iter()
            .filter(|(sql, _)| sql == PRUNE_STALE)
            .count();
        assert_eq!(prune_count, 1, "second colliding app must not prune");
    }

    #[test]
    fn sync_rejects_duplicate_account_login_and_invalid_ids_before_writes() {
        let mut entries = BTreeMap::new();
        entries.insert(
            "dup".to_string(),
            (
                sample_meta("fleet-dup", 11),
                vec![sample_inst(1, "acme"), sample_inst(2, "acme")],
            ),
        );
        let gh = MockGh { entries };
        let db = MockSql::default();
        let err = sync(&db, &gh, &MockJwts, &["dup"], &|| 1_700_000_000)
            .expect_err("duplicate account_login in installations must fail closed");
        assert!(
            err.contains("duplicate installation for account 'acme'"),
            "{err}"
        );
        assert!(
            !db.calls.borrow().iter().any(|(sql, _)| sql == PRUNE_STALE),
            "rejected app must not execute PRUNE_STALE"
        );
    }

    #[test]
    fn sync_clamps_backward_clock_skew_to_started_at() {
        let mut entries = BTreeMap::new();
        entries.insert(
            "app".to_string(),
            (sample_meta("fleet-skew", 12), vec![sample_inst(5, "acme")]),
        );
        let gh = MockGh { entries };
        let db = MockSql::default();
        let ticks = [1_700_000_500_i64, 1_700_000_100, 1_700_000_050];
        let idx = Cell::new(0usize);
        let clock = || {
            let i = idx.get();
            idx.set((i + 1).min(ticks.len() - 1));
            ticks[i]
        };
        let report = sync(&db, &gh, &MockJwts, &["app"], &clock).expect("sync should succeed");
        assert_eq!(report.run_id, 42);
        let calls = db.calls.borrow();
        let finish_args = calls
            .iter()
            .find(|(sql, _)| sql == FINISH_RUN)
            .map(|(_, a)| a.clone())
            .expect("FINISH_RUN recorded");
        assert_eq!(finish_args[0], json!(1_700_000_500));
        let app_args = calls
            .iter()
            .find(|(sql, _)| sql == UPSERT_APP)
            .map(|(_, a)| a.clone())
            .expect("UPSERT_APP recorded");
        assert_eq!(app_args[6], json!(1_700_000_500));
    }
}
