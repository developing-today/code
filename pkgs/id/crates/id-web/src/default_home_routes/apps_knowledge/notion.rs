//! Notion workspace and importer routes (`/api/notion/*`). Split from
//! `apps_knowledge.rs` (F11.10).

use super::*;
use crate::default_home_routes::apps_common::canonical_json;

// =============================================================================
// Notion Workspace & Importer (`/api/notion/*`)
// =============================================================================

pub(super) async fn api_notion_page_post(
    State(state): State<AppState>,
    Json(raw): Json<Value>,
) -> Response {
    let id = raw
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("page-1")
        .to_owned();
    let owner = raw
        .get("owner")
        .and_then(Value::as_str)
        .unwrap_or("alice")
        .to_owned();
    let object_policy = raw.get("object_policy").cloned();
    let owner_user_default = raw.get("owner_user_default").cloned();

    let page = NotionPage {
        owner,
        object_policy,
        owner_user_default,
        raw: raw.clone(),
    };
    {
        let kn = &state.default_home.routes_state().knowledge;
        kn.notion
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .pages
            .insert(id, page);
    }
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_KNOWLEDGE)
        .await
    {
        return resp;
    }

    json_nosniff(StatusCode::OK, json!({ "ok": true, "page": raw }))
}

#[derive(Debug, Deserialize)]
pub(super) struct NotionPageQuery {
    id: String,
    actor: Option<String>,
    server_config: Option<String>,
}

pub(super) async fn api_notion_page_get(
    State(state): State<AppState>,
    Query(query): Query<NotionPageQuery>,
) -> Response {
    let actor = query.actor.as_deref().unwrap_or("anon");
    let server_val = query.server_config.map(Value::String);
    let kn = &state.default_home.routes_state().knowledge;
    let notion = kn.notion.read().unwrap_or_else(PoisonError::into_inner);
    let Some(page) = notion.pages.get(&query.id) else {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "access_denied" }),
        );
    };
    let dec = evaluate_read_authority(
        &page.owner,
        page.object_policy.as_ref(),
        page.owner_user_default.as_ref(),
        server_val.as_ref(),
        actor,
    );
    if !dec.allowed {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "access_denied" }),
        );
    }
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "level": dec.level,
            "page": page.raw,
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct NotionDbReq {
    id: String,
    rows: Option<Vec<Value>>,
}

pub(super) async fn api_notion_db(
    State(state): State<AppState>,
    Json(req): Json<NotionDbReq>,
) -> Response {
    let rows = req.rows.unwrap_or_default();
    let count = rows.len();
    {
        let kn = &state.default_home.routes_state().knowledge;
        kn.notion
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .databases
            .insert(req.id.clone(), NotionDb { rows });
    }
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_KNOWLEDGE)
        .await
    {
        return resp;
    }
    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "id": req.id, "count": count }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct NotionDbQueryReq {
    id: String,
    filter_status: Option<String>,
    sort_by: Option<String>,
}

pub(super) async fn api_notion_db_query(
    State(state): State<AppState>,
    Json(req): Json<NotionDbQueryReq>,
) -> Response {
    let kn = &state.default_home.routes_state().knowledge;
    let notion = kn.notion.read().unwrap_or_else(PoisonError::into_inner);
    let Some(db) = notion.databases.get(&req.id) else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "not_found" }),
        );
    };

    let mut rows: Vec<Value> = db
        .rows
        .iter()
        .filter(|row| {
            req.filter_status
                .as_deref()
                .is_none_or(|st| row.get("status").and_then(Value::as_str) == Some(st))
        })
        .cloned()
        .collect();

    if let Some(ref field) = req.sort_by {
        rows.sort_by(|a, b| {
            let va = a.get(field);
            let vb = b.get(field);
            match (va, vb) {
                (Some(Value::String(sa)), Some(Value::String(sb))) => sa.cmp(sb),
                (Some(Value::Number(na)), Some(Value::Number(nb))) => na
                    .as_f64()
                    .unwrap_or(0.0)
                    .total_cmp(&nb.as_f64().unwrap_or(0.0)),
                _ => canonical_json(va.unwrap_or(&Value::Null))
                    .cmp(&canonical_json(vb.unwrap_or(&Value::Null))),
            }
        });
    }

    let rollup_total: f64 = rows
        .iter()
        .filter_map(|r| r.get("points").and_then(Value::as_f64))
        .sum();
    let rollup_val = if (rollup_total.fract()).abs() < f64::EPSILON {
        #[allow(clippy::cast_possible_truncation)]
        let int_total = rollup_total as i64;
        json!(int_total)
    } else {
        json!(rollup_total)
    };

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "rows": rows,
            "rollup_total": rollup_val,
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct NotionImportReq {
    notion_version: String,
    cursors: Option<Vec<String>>,
    pages: Option<Vec<Value>>,
}

pub(super) async fn api_notion_import(
    State(state): State<AppState>,
    Json(req): Json<NotionImportReq>,
) -> Response {
    if req.notion_version != "2025-09-03" {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": "unsupported_notion_api_version",
                "expected": "2025-09-03",
            }),
        );
    }

    let mut seen_cursors = HashSet::new();
    for cursor in req.cursors.unwrap_or_default() {
        if !seen_cursors.insert(cursor) {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "pagination_cycle_detected" }),
            );
        }
    }

    let (created, updated, total_items) = {
        let kn = &state.default_home.routes_state().knowledge;
        let mut notion = kn.notion.write().unwrap_or_else(PoisonError::into_inner);
        let mut created = 0usize;
        let mut updated = 0usize;

        for page in req.pages.unwrap_or_default() {
            let ext_id = page
                .get("external_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            if ext_id.is_empty() {
                continue;
            }
            let digest = sha256_hex(canonical_json(&page).as_bytes());
            match notion.imported_by_external_id.get(&ext_id) {
                Some((existing_digest, _)) if *existing_digest == digest => {}
                Some(_) => {
                    notion
                        .imported_by_external_id
                        .insert(ext_id, (digest, page.clone()));
                    updated += 1;
                }
                None => {
                    notion
                        .imported_by_external_id
                        .insert(ext_id, (digest, page.clone()));
                    notion.items.push(page);
                    created += 1;
                }
            }
        }

        (created, updated, notion.items.len())
    };
    if (created > 0 || updated > 0)
        && let Err(resp) = state
            .default_home
            .persist_route_namespace(NS_KNOWLEDGE)
            .await
    {
        return resp;
    }
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "created": created,
            "updated": updated,
            "total_items": total_items,
            "manifest": {
                "notion_version": "2025-09-03",
                "auth_redacted": true,
                "fidelity": [
                    { "class": "exact", "feature": "headings_and_paragraphs" },
                    { "class": "degrades", "feature": "notion_callouts_to_blockquotes" },
                    { "class": "user-choice", "feature": "external_embed_handling" },
                    { "class": "unsupported", "feature": "synced_proprietary_widgets" }
                ],
            },
        }),
    )
}
