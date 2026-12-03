//! Permission drift (developing-today/code#8884): re-read each App's
//! own declared permission set and every installation's granted set
//! straight from GitHub, and name each installation whose grant differs.
//! An org that has not accepted an App's updated permissions shows up
//! here until someone approves the request. Read-only: nothing is
//! written to the registry.

use crate::sync::{AppJwt, AppMeta, GitHubApi, Installation};
use serde_json::{Map, Value, json};

/// One installation whose granted permissions differ from its App's
/// declared set. Each list is sorted by permission name.
#[derive(Debug, Clone, PartialEq)]
pub struct Drift {
    pub app: String,
    pub account_login: String,
    pub installation_id: i64,
    /// Declared by the App, not granted: `(name, declared level)`.
    pub missing: Vec<(String, String)>,
    /// Granted, no longer declared: `(name, granted level)`.
    pub extra: Vec<(String, String)>,
    /// Granted at another level: `(name, declared, granted)`.
    pub changed: Vec<(String, String, String)>,
}

fn levels(v: &Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

fn level(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}

/// Compare one installation's grant with its App's declared set.
pub fn compare(app: &AppMeta, inst: &Installation) -> Option<Drift> {
    let declared = levels(&app.permissions);
    let granted = levels(&inst.permissions);
    let mut drift = Drift {
        app: app.slug.clone(),
        account_login: inst.account_login.clone(),
        installation_id: inst.installation_id,
        missing: Vec::new(),
        extra: Vec::new(),
        changed: Vec::new(),
    };
    for (name, want) in &declared {
        match granted.get(name) {
            None => drift.missing.push((name.clone(), level(want))),
            Some(have) if have != want => {
                drift.changed.push((name.clone(), level(want), level(have)));
            }
            Some(_) => {}
        }
    }
    for (name, have) in &granted {
        if !declared.contains_key(name) {
            drift.extra.push((name.clone(), level(have)));
        }
    }
    let clean = drift.missing.is_empty() && drift.extra.is_empty() && drift.changed.is_empty();
    (!clean).then_some(drift)
}

/// Re-read every App and its installations and return the drifting
/// installations, in App order then GitHub's installation order.
/// `org`, when given, keeps only that account login (case-insensitive).
pub fn drift(
    gh: &dyn GitHubApi,
    jwts: &dyn AppJwt,
    apps: &[&str],
    org: Option<&str>,
) -> Result<Vec<Drift>, String> {
    let mut out = Vec::new();
    for app in apps {
        let jwt = jwts.jwt(app)?;
        let meta = gh.app(&jwt)?;
        for inst in gh.installations(&jwt)? {
            if org.is_some_and(|o| !o.eq_ignore_ascii_case(&inst.account_login)) {
                continue;
            }
            if let Some(d) = compare(&meta, &inst) {
                out.push(d);
            }
        }
    }
    Ok(out)
}

/// One line per drifting installation, or a single "no drift" line.
pub fn render_text(drifts: &[Drift]) -> String {
    if drifts.is_empty() {
        return "no drift: every installation matches its App's declared permissions\n".into();
    }
    let mut out = String::new();
    for d in drifts {
        let mut parts = Vec::new();
        for (n, l) in &d.missing {
            parts.push(format!("missing {n}={l}"));
        }
        for (n, want, have) in &d.changed {
            parts.push(format!("{n} {have} (declared {want})"));
        }
        for (n, l) in &d.extra {
            parts.push(format!("extra {n}={l}"));
        }
        out.push_str(&format!(
            "drift {} {} installation {}: {}\n",
            d.app,
            d.account_login,
            d.installation_id,
            parts.join(", ")
        ));
    }
    out
}

pub fn render_json(drifts: &[Drift]) -> Value {
    let rows: Vec<Value> = drifts
        .iter()
        .map(|d| {
            json!({
                "app": d.app,
                "org": d.account_login,
                "installation_id": d.installation_id,
                "missing": d.missing.iter().map(|(n, l)| json!({"permission": n, "declared": l})).collect::<Vec<_>>(),
                "changed": d.changed.iter().map(|(n, w, h)| json!({"permission": n, "declared": w, "granted": h})).collect::<Vec<_>>(),
                "extra": d.extra.iter().map(|(n, l)| json!({"permission": n, "granted": l})).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({ "drift": rows })
}
