//! Interchange export and import, and the fail-closed native export
//! (`/api/interchange/*`). Split from `apps_knowledge.rs` (F11.10).

use super::*;
use std::fmt::Write as _;

use crate::default_home_routes::apps_common::{confine_temp_dir, verify_ed25519_canonical};
use crate::default_home_routes::apps_knowledge_io::{
    err_resp, policy_is_restrictive, read_confined_regular_file, sanitize_interchange_body,
    write_confined_batch,
};

// =============================================================================
// Interchange Export & Fail-Closed Native Export (`/api/interchange/*`)
// =============================================================================

#[derive(Debug, Deserialize)]
pub(super) struct InterchangeExportReq {
    actor: Option<String>,
    out_dir: String,
    profile: Option<String>,
}

pub(super) async fn api_interchange_export(
    State(state): State<AppState>,
    Json(req): Json<InterchangeExportReq>,
) -> Response {
    let out_dir = match confine_temp_dir(&req.out_dir) {
        Ok(d) => d,
        Err(_err) => return err_resp(StatusCode::BAD_REQUEST, "invalid_out_dir"),
    };

    let actor = req.actor.as_deref().unwrap_or("alice");
    let profile = req.profile.as_deref().unwrap_or("obsidian");
    let server_deny = Value::String("deny".to_owned());

    let mut exported = Vec::new();
    let mut mapping_ledger = BTreeMap::new();
    let mut file_writes: Vec<(String, Vec<u8>)> = Vec::new();
    let mut att_writes: Vec<(String, Vec<u8>)> = Vec::new();

    {
        let kn = &state.default_home.routes_state().knowledge;
        let ic = kn
            .interchange
            .read()
            .unwrap_or_else(PoisonError::into_inner);

        for obj in ic.objects.values() {
            let dec = evaluate_read_authority(
                &obj.owner,
                Some(&obj.object_policy),
                None,
                Some(&server_deny),
                actor,
            );
            if !dec.allowed {
                continue;
            }
            let filename = format!("{}-{}.md", obj.namespace, obj.id);
            let tags_yaml = obj.tags.join(", ");
            let safe_body = sanitize_interchange_body(&obj.body);
            let mut md = String::new();
            let _ = writeln!(md, "---");
            let _ = writeln!(md, "_id_export_id: {}", obj.id);
            let _ = writeln!(md, "_id_revision_id: {}", obj.revision);
            let _ = writeln!(md, "title: {}", obj.title);
            let _ = writeln!(md, "tags: [{tags_yaml}]");
            let _ = writeln!(md, "---");
            let _ = writeln!(md, "{safe_body}");

            file_writes.push((filename.clone(), md.into_bytes()));

            let attachment_rel: Option<String> = if let Some((att_name, att_body)) = &obj.attachment
            {
                let prefix = &sha256_hex(att_body.as_bytes())[..12];
                let att_file = format!("{prefix}-{att_name}");
                let rel = format!("_attachments/{att_file}");
                att_writes.push((att_file, att_body.as_bytes().to_vec()));
                Some(rel)
            } else {
                None
            };

            mapping_ledger.insert(obj.id.clone(), filename.clone());
            exported.push(json!({
                "export_id": obj.id,
                "namespace": obj.namespace,
                "revision": obj.revision,
                "title": obj.title,
                "file": filename,
                "attachment": attachment_rel,
            }));
        }
    }

    let manifest = json!({
        "schema": "id-interchange/v1",
        "profile": profile,
        "exported": exported,
        "mapping_ledger": mapping_ledger,
    });
    file_writes.push((
        "manifest.json".to_owned(),
        serde_json::to_vec_pretty(&manifest).unwrap_or_default(),
    ));
    if let Err((status, code)) = write_confined_batch(&out_dir, &file_writes, &att_writes) {
        return err_resp(status, code);
    }

    json_nosniff(StatusCode::OK, json!({ "ok": true, "manifest": manifest }))
}

#[derive(Debug, Deserialize)]
pub(super) struct InterchangeImportReq {
    in_dir: String,
}

pub(super) async fn api_interchange_import(Json(req): Json<InterchangeImportReq>) -> Response {
    let in_dir = match confine_temp_dir(&req.in_dir) {
        Ok(d) => d,
        Err(_err) => return err_resp(StatusCode::BAD_REQUEST, "invalid_in_dir"),
    };
    let manifest_raw = match read_confined_regular_file(&in_dir, "manifest.json") {
        Ok(raw) => raw,
        Err("invalid_entry_path") => {
            return err_resp(StatusCode::BAD_REQUEST, "invalid_entry_path");
        }
        Err(_) => return err_resp(StatusCode::BAD_REQUEST, "missing_manifest"),
    };
    let Ok(manifest) = serde_json::from_str::<Value>(&manifest_raw) else {
        return err_resp(StatusCode::BAD_REQUEST, "invalid_manifest");
    };

    let mut imported = Vec::new();
    for entry in manifest
        .get("exported")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    {
        let file = entry.get("file").and_then(Value::as_str).unwrap_or("");
        let md = match read_confined_regular_file(&in_dir, file) {
            Ok(md) => md,
            Err("invalid_entry_path") => {
                return err_resp(StatusCode::BAD_REQUEST, "invalid_entry_path");
            }
            Err(_) => return err_resp(StatusCode::BAD_REQUEST, "missing_entry_file"),
        };
        imported.push(json!({
            "export_id": entry.get("export_id").cloned().unwrap_or(Value::Null),
            "title": entry.get("title").cloned().unwrap_or(Value::Null),
            "md": md,
        }));
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "schema": "id-interchange/v1",
            "imported": imported,
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct NativeExportReq {
    actor: Option<String>,
    out_dir: String,
}

pub(super) async fn api_interchange_native_export(
    State(state): State<AppState>,
    Json(req): Json<NativeExportReq>,
) -> Response {
    let out_dir = match confine_temp_dir(&req.out_dir) {
        Ok(d) => d,
        Err(_err) => return err_resp(StatusCode::BAD_REQUEST, "invalid_out_dir"),
    };
    let actor = req.actor.as_deref().unwrap_or("alice");
    let server_deny = Value::String("deny".to_owned());

    let archive = {
        let kn = &state.default_home.routes_state().knowledge;
        let ic = kn
            .interchange
            .read()
            .unwrap_or_else(PoisonError::into_inner);

        // R11 Fail-Closed Closure Check BEFORE writing ANY file to `out_dir`!
        for ev in &ic.signed_events {
            let mut required_ids = vec![ev.object_id.as_str()];
            for r in &ev.refs {
                required_ids.push(r.as_str());
            }
            for oid in required_ids {
                let Some(obj) = ic.objects.get(oid) else {
                    return err_resp(StatusCode::FORBIDDEN, "access_closure_refused");
                };
                let dec = evaluate_read_authority(
                    &obj.owner,
                    Some(&obj.object_policy),
                    None,
                    Some(&server_deny),
                    actor,
                );
                if !dec.allowed {
                    return err_resp(StatusCode::FORBIDDEN, "access_closure_refused");
                }
            }
        }

        let objects_json: Vec<Value> = ic
            .objects
            .values()
            .map(|o| {
                json!({
                    "id": o.id,
                    "title": o.title,
                    "object_policy": o.object_policy,
                })
            })
            .collect();
        json!({
            "schema": "id-native-export/v1",
            "objects": objects_json,
        })
    };

    let files = [(
        "native-archive.json".to_owned(),
        serde_json::to_vec_pretty(&archive).unwrap_or_default(),
    )];
    if let Err((status, code)) = write_confined_batch(&out_dir, &files, &[]) {
        return err_resp(status, code);
    }

    json_nosniff(StatusCode::OK, json!({ "ok": true, "archive": archive }))
}

#[derive(Debug, Deserialize)]
pub(super) struct NativeImportReq {
    archive: Value,
    signature: String,
    pubkey: String,
}

pub(super) async fn api_interchange_native_import(
    State(state): State<AppState>,
    Json(req): Json<NativeImportReq>,
) -> Response {
    if !verify_ed25519_canonical(&req.archive, &req.signature, &req.pubkey) {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "tampered_archive_rejected_atomically" }),
        );
    }
    let objs = req
        .archive
        .get("objects")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let kn = &state.default_home.routes_state().knowledge;
    let mut ic = kn
        .interchange
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    let mut seen_restrictive: HashSet<String> = objs
        .iter()
        .filter(|obj| obj.get("object_policy").is_none_or(policy_is_restrictive))
        .map(|obj| {
            obj.get("id")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_owned()
        })
        .collect();
    let mut restored = Vec::with_capacity(objs.len());
    for obj in objs {
        let id = obj.get("id").and_then(Value::as_str).unwrap_or("unknown");
        let existing_restrictive = seen_restrictive.contains(id)
            || ic
                .objects
                .get(id)
                .is_some_and(|existing| policy_is_restrictive(&existing.object_policy))
            || ic.restored.iter().any(|prev| {
                prev.get("id").and_then(Value::as_str) == Some(id)
                    && prev
                        .get("effective_policy")
                        .is_some_and(policy_is_restrictive)
            });
        // R10: restore NEVER widens ACLs — clamp already-private objects & defaults to private!
        let effective_policy = if existing_restrictive {
            "private"
        } else {
            match obj.get("object_policy").and_then(Value::as_str) {
                Some("private" | "deny") | None => "private",
                Some(other) => other,
            }
        };
        if existing_restrictive || effective_policy != "public" {
            seen_restrictive.insert(id.to_owned());
        }
        restored.push(json!({
            "id": id,
            "effective_policy": effective_policy,
        }));
    }
    ic.restored.extend(restored.clone());

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "restored_count": restored.len(),
            "restored": restored,
        }),
    )
}
