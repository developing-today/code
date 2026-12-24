//! Interchange Markdown/Obsidian export/import and fail-closed native archive
//! export/import HTTP routes (`/api/interchange/*`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::{PoisonError, RwLock};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::post;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::AppState;

use super::NS_INTERCHANGE;
use super::apps_common::{
    confine_temp_dir, evaluate_read_authority, json_nosniff, sha256_hex, verify_ed25519_canonical,
};
use super::apps_knowledge_io::{
    err_resp, is_safe_single_filename, policy_is_restrictive, read_confined_regular_file,
    sanitize_interchange_body, write_confined_batch,
};

const MAX_INTERCHANGE_ID_CHARS: usize = 128;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct InterchangeObject {
    id: String,
    namespace: String,
    title: String,
    body: String,
    #[serde(default)]
    tags: Vec<String>,
    owner: String,
    object_policy: Value,
    revision: String,
    #[serde(default)]
    attachment: Option<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct InterchangeSignedEvent {
    object_id: String,
    #[serde(default)]
    refs: Vec<String>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct InterchangeInner {
    #[serde(default)]
    objects: BTreeMap<String, InterchangeObject>,
    #[serde(default)]
    signed_events: Vec<InterchangeSignedEvent>,
    #[serde(default)]
    restored: Vec<Value>,
}

/// Per-`AppState` mutable state for Interchange objects, signed events, and restored records.
#[derive(Debug, Default)]
pub(crate) struct InterchangeState {
    inner: RwLock<InterchangeInner>,
}

impl InterchangeState {
    /// Snapshot this state namespace as deterministic JSON bytes for ACID persistence.
    pub(crate) fn snapshot_json_bytes(&self) -> Result<Vec<u8>, serde_json::Error> {
        let snap = self
            .inner
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        serde_json::to_vec(&snap)
    }

    /// Hydrate this state namespace from persisted JSON bytes.
    pub(crate) fn from_persisted_bytes(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let inner: InterchangeInner = serde_json::from_slice(bytes)?;
        Ok(Self {
            inner: RwLock::new(inner),
        })
    }
}

/// Build the Interchange export/import router (`/api/interchange/*`).
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/interchange/object", post(api_interchange_object_post))
        .route("/api/interchange/event", post(api_interchange_event_post))
        .route("/api/interchange/export", post(api_interchange_export))
        .route("/api/interchange/import", post(api_interchange_import))
        .route(
            "/api/interchange/native-export",
            post(api_interchange_native_export),
        )
        .route(
            "/api/interchange/native-import",
            post(api_interchange_native_import),
        )
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct InterchangeAttachmentIn {
    name: String,
    #[serde(alias = "data")]
    body: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct InterchangeObjectPostReq {
    id: String,
    namespace: Option<String>,
    title: Option<String>,
    body: Option<String>,
    tags: Option<Vec<String>>,
    owner: Option<String>,
    object_policy: Option<Value>,
    revision: Option<String>,
    attachment: Option<InterchangeAttachmentIn>,
    actor: Option<String>,
}

async fn api_interchange_object_post(
    State(state): State<AppState>,
    Json(req): Json<InterchangeObjectPostReq>,
) -> Response {
    let id = req.id.trim();
    if id.is_empty()
        || id.chars().count() > MAX_INTERCHANGE_ID_CHARS
        || !is_safe_single_filename(id)
    {
        return err_resp(StatusCode::BAD_REQUEST, "invalid_id");
    }

    let namespace = req
        .namespace
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("default");
    if namespace.chars().count() > MAX_INTERCHANGE_ID_CHARS || !is_safe_single_filename(namespace) {
        return err_resp(StatusCode::BAD_REQUEST, "invalid_id");
    }

    let attachment = match req.attachment {
        Some(att) => {
            let att_name = att.name.trim();
            if att_name.is_empty()
                || att_name.chars().count() > MAX_INTERCHANGE_ID_CHARS
                || !is_safe_single_filename(att_name)
            {
                return err_resp(StatusCode::BAD_REQUEST, "invalid_attachment_name");
            }
            Some((att_name.to_owned(), att.body))
        }
        None => None,
    };

    let revision = req
        .revision
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("rev-1")
        .to_owned();
    let owner = req
        .owner
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("alice")
        .to_owned();
    let object_policy = req
        .object_policy
        .unwrap_or_else(|| Value::String("private".to_owned()));
    let title = req.title.unwrap_or_else(|| id.to_owned());
    let body = req.body.unwrap_or_default();
    let tags = req.tags.unwrap_or_default();

    {
        let ic_state = &state.default_home.routes_state().interchange;
        let mut ic = ic_state
            .inner
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(existing) = ic.objects.get(id) {
            let caller = req.actor.as_deref().unwrap_or("anon");
            if caller != existing.owner {
                return err_resp(StatusCode::FORBIDDEN, "access_denied");
            }
        }
        ic.objects.insert(
            id.to_owned(),
            InterchangeObject {
                id: id.to_owned(),
                namespace: namespace.to_owned(),
                title,
                body,
                tags,
                owner,
                object_policy,
                revision: revision.clone(),
                attachment,
            },
        );
    }

    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_INTERCHANGE)
        .await
    {
        return resp;
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "id": id,
            "namespace": namespace,
            "revision": revision,
        }),
    )
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct InterchangeEventPostReq {
    event_id: Option<String>,
    object_id: String,
    #[serde(default)]
    refs: Vec<String>,
    actor: Option<String>,
    payload: Option<Value>,
}

async fn api_interchange_event_post(
    State(state): State<AppState>,
    Json(req): Json<InterchangeEventPostReq>,
) -> Response {
    let _ = (&req.event_id, &req.actor, &req.payload);
    let object_id = req.object_id.trim();
    if object_id.is_empty()
        || object_id.chars().count() > MAX_INTERCHANGE_ID_CHARS
        || !is_safe_single_filename(object_id)
    {
        return err_resp(StatusCode::BAD_REQUEST, "invalid_object_id");
    }

    let mut clean_refs: Vec<String> = Vec::with_capacity(req.refs.len());
    for raw_ref in &req.refs {
        let r = raw_ref.trim();
        if r.is_empty()
            || r.chars().count() > MAX_INTERCHANGE_ID_CHARS
            || !is_safe_single_filename(r)
        {
            return err_resp(StatusCode::BAD_REQUEST, "invalid_ref");
        }
        if !clean_refs.iter().any(|existing| existing == r) {
            clean_refs.push(r.to_owned());
        }
    }

    let (inserted, event_count) = {
        let ic_state = &state.default_home.routes_state().interchange;
        let mut ic = ic_state
            .inner
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let dup = ic
            .signed_events
            .iter()
            .any(|e| e.object_id == object_id && e.refs == clean_refs);
        if !dup {
            ic.signed_events.push(InterchangeSignedEvent {
                object_id: object_id.to_owned(),
                refs: clean_refs.clone(),
            });
        }
        (!dup, ic.signed_events.len())
    };

    if inserted
        && let Err(resp) = state
            .default_home
            .persist_route_namespace(NS_INTERCHANGE)
            .await
    {
        return resp;
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "object_id": object_id,
            "refs": clean_refs,
            "event_count": event_count,
        }),
    )
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct InterchangeExportReq {
    actor: Option<String>,
    out_dir: String,
    profile: Option<String>,
    object_ids: Option<Vec<String>>,
}

async fn api_interchange_export(
    State(state): State<AppState>,
    Json(req): Json<InterchangeExportReq>,
) -> Response {
    let out_dir = match confine_temp_dir(&req.out_dir) {
        Ok(d) => d,
        Err(_err) => return err_resp(StatusCode::BAD_REQUEST, "invalid_out_dir"),
    };

    let actor = req
        .actor
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("anon");
    let profile = req.profile.as_deref().unwrap_or("obsidian");
    let server_deny = Value::String("deny".to_owned());
    let scope_ids: Option<HashSet<&str>> = req
        .object_ids
        .as_ref()
        .map(|ids| ids.iter().map(String::as_str).collect());

    let mut exported = Vec::new();
    let mut mapping_ledger = BTreeMap::new();
    let mut file_writes: Vec<(String, Vec<u8>)> = Vec::new();
    let mut att_writes: Vec<(String, Vec<u8>)> = Vec::new();

    {
        let ic_state = &state.default_home.routes_state().interchange;
        let ic = ic_state
            .inner
            .read()
            .unwrap_or_else(PoisonError::into_inner);

        for obj in ic.objects.values() {
            if let Some(ref filter) = scope_ids
                && !filter.contains(obj.id.as_str())
            {
                continue;
            }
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
#[serde(deny_unknown_fields)]
struct InterchangeImportReq {
    in_dir: String,
}

async fn api_interchange_import(Json(req): Json<InterchangeImportReq>) -> Response {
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
#[serde(deny_unknown_fields)]
struct NativeExportReq {
    actor: Option<String>,
    out_dir: String,
    object_ids: Option<Vec<String>>,
}

// An event connects its object with every reference. Bidirectional adjacency
// preserves the existing closure even when the seed appears only as a reference.
// Each event reference is indexed once, rather than rescanning all events per hop.
fn connected_objects<'a>(
    seeds: &HashSet<&'a str>,
    events: &'a [InterchangeSignedEvent],
) -> HashSet<&'a str> {
    let mut neighbors = HashMap::<&str, Vec<&str>>::new();
    for event in events {
        let object = event.object_id.as_str();
        for reference in &event.refs {
            let reference = reference.as_str();
            neighbors.entry(object).or_default().push(reference);
            neighbors.entry(reference).or_default().push(object);
        }
    }

    let mut reachable = seeds.clone();
    let mut pending: Vec<&str> = seeds.iter().copied().collect();
    while let Some(object) = pending.pop() {
        if let Some(adjacent) = neighbors.get(object) {
            for &neighbor in adjacent {
                if reachable.insert(neighbor) {
                    pending.push(neighbor);
                }
            }
        }
    }
    reachable
}

async fn api_interchange_native_export(
    State(state): State<AppState>,
    Json(req): Json<NativeExportReq>,
) -> Response {
    let out_dir = match confine_temp_dir(&req.out_dir) {
        Ok(d) => d,
        Err(_err) => return err_resp(StatusCode::BAD_REQUEST, "invalid_out_dir"),
    };
    let actor = req
        .actor
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("anon");
    let server_deny = Value::String("deny".to_owned());
    let scope_ids: Option<HashSet<&str>> = req
        .object_ids
        .as_ref()
        .map(|ids| ids.iter().map(String::as_str).collect());

    let archive = {
        let ic_state = &state.default_home.routes_state().interchange;
        let ic = ic_state
            .inner
            .read()
            .unwrap_or_else(PoisonError::into_inner);

        // R11 Fail-Closed Transitive Closure Check BEFORE writing ANY file to `out_dir`!
        let export_set: Option<HashSet<&str>> = if let Some(ref seeds) = scope_ids {
            let reachable = connected_objects(seeds, &ic.signed_events);
            for &oid in &reachable {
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
            Some(reachable)
        } else {
            for ev in &ic.signed_events {
                for oid in
                    std::iter::once(ev.object_id.as_str()).chain(ev.refs.iter().map(String::as_str))
                {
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
            for obj in ic.objects.values() {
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
            None
        };

        let objects_json: Vec<Value> = ic
            .objects
            .values()
            .filter(|o| {
                export_set
                    .as_ref()
                    .is_none_or(|filter| filter.contains(o.id.as_str()))
            })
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
#[serde(deny_unknown_fields)]
struct NativeImportReq {
    archive: Value,
    signature: String,
    pubkey: String,
}

async fn api_interchange_native_import(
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

    let restored = {
        let ic_state = &state.default_home.routes_state().interchange;
        let mut ic = ic_state
            .inner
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
        restored
    };

    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_INTERCHANGE)
        .await
    {
        return resp;
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "restored_count": restored.len(),
            "restored": restored,
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(object_id: &str, refs: &[&str]) -> InterchangeSignedEvent {
        InterchangeSignedEvent {
            object_id: object_id.to_owned(),
            refs: refs
                .iter()
                .map(|reference| (*reference).to_owned())
                .collect(),
        }
    }

    #[test]
    fn interchange_checkpoint_keeps_revision_and_reference_order() -> serde_json::Result<()> {
        let fixture = json!({
            "objects": {
                "note": {
                    "id": "note",
                    "namespace": "fixture",
                    "title": "Field notes",
                    "body": "A durable draft",
                    "tags": ["draft", "notes"],
                    "owner": "fixture-author",
                    "object_policy": {},
                    "revision": "rev-2",
                    "attachment": ["sample.txt", "fixture-attachment"]
                },
                "outline": {
                    "id": "outline",
                    "namespace": "fixture",
                    "title": "Outline",
                    "body": "",
                    "owner": "fixture-author",
                    "object_policy": {},
                    "revision": "rev-1"
                }
            },
            "signed_events": [
                {"object_id": "note", "refs": ["outline", "earlier"]},
                {"object_id": "note", "refs": ["outline", "later"]}
            ],
            "restored": [
                {"object_id": "note", "source_revision": "rev-1"},
                {"object_id": "note", "source_revision": "rev-2"}
            ]
        });
        let input = serde_json::to_vec(&fixture)?;
        let state = InterchangeState::from_persisted_bytes(&input)?;
        let first = state.snapshot_json_bytes()?;
        let reopened = InterchangeState::from_persisted_bytes(&first)?;
        let second = reopened.snapshot_json_bytes()?;

        let mut expected = fixture;
        expected["objects"]["outline"]["tags"] = json!([]);
        expected["objects"]["outline"]["attachment"] = json!(null);
        let observed: Value = serde_json::from_slice(&first)?;
        assert_eq!(observed, expected);
        assert_eq!(second, first);
        Ok(())
    }

    #[test]
    fn connected_export_objects_follow_reverse_cycles_and_duplicate_edges() {
        let events = vec![
            event("other", &["another"]),
            event("last", &["middle", "middle", "first"]),
            event("first", &["middle"]),
            event("middle", &["leaf", "middle"]),
        ];
        let expected = HashSet::from(["first", "middle", "last", "leaf"]);
        for seed in ["first", "middle", "last", "leaf"] {
            assert_eq!(connected_objects(&HashSet::from([seed]), &events), expected);
        }
    }

    #[test]
    fn connected_export_objects_keep_unresolved_and_isolated_ids_for_validation() {
        let events = vec![event("first", &["unresolved"]), event("alone", &[])];
        assert_eq!(
            connected_objects(&HashSet::from(["first", "alone", "unknown"]), &events),
            HashSet::from(["first", "alone", "unknown", "unresolved"])
        );
        assert!(connected_objects(&HashSet::new(), &events).is_empty());
    }

    #[test]
    fn connected_export_objects_are_order_independent_across_selected_components() {
        fn component(prefix: &str, count: usize) -> Vec<String> {
            (0..count)
                .map(|index| format!("{prefix}-{index:03}"))
                .collect()
        }

        let first = component("first", 120);
        let second = component("second", 90);
        let unrelated = component("unrelated", 64);
        let mut events = Vec::new();
        for chain in [&first, &second, &unrelated] {
            for (offset, pair) in chain.windows(2).enumerate() {
                let (from, to) = if offset % 2 == 0 {
                    (pair[1].as_str(), pair[0].as_str())
                } else {
                    (pair[0].as_str(), pair[1].as_str())
                };
                events.push(event(from, &[to, to, from]));
            }
        }

        let seeds = HashSet::from([first[64].as_str(), second[0].as_str(), "isolated"]);
        // The fixture defines membership independently of the edge order.
        let expected: HashSet<_> = first
            .iter()
            .chain(&second)
            .map(String::as_str)
            .chain(std::iter::once("isolated"))
            .collect();
        assert_eq!(expected.len(), 211);
        assert_eq!(connected_objects(&seeds, &events), expected);
        events.reverse();
        assert_eq!(connected_objects(&seeds, &events), expected);
        let shift = events.len() / 3;
        events.rotate_left(shift);
        assert_eq!(connected_objects(&seeds, &events), expected);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_deny_unknown_fields_tests {
    use super::*;

    #[test]
    fn interchange_persisted_structs_reject_unknown_fields() {
        let obj_err = serde_json::from_str::<InterchangeObject>(
            r#"{
                "id": "o1",
                "namespace": "ns",
                "title": "t",
                "body": "b",
                "owner": "alice",
                "object_policy": {},
                "revision": "r1",
                "extra": 1
            }"#,
        )
        .unwrap_err();
        assert!(obj_err.to_string().contains("unknown field"));

        let evt_err = serde_json::from_str::<InterchangeSignedEvent>(
            r#"{"object_id": "o1", "refs": [], "extra": true}"#,
        )
        .unwrap_err();
        assert!(evt_err.to_string().contains("unknown field"));

        let state_err = InterchangeState::from_persisted_bytes(
            br#"{"objects": {}, "signed_events": [], "restored": [], "rogue": 1}"#,
        )
        .unwrap_err();
        assert!(state_err.to_string().contains("unknown field"));
    }

    #[test]
    fn interchange_request_structs_reject_unknown_fields() {
        let alias_ok: InterchangeAttachmentIn =
            serde_json::from_str(r#"{"name": "a.txt", "data": "hello"}"#).unwrap();
        assert_eq!(alias_ok.body, "hello");

        let att_err = serde_json::from_str::<InterchangeAttachmentIn>(
            r#"{"name": "a.txt", "body": "hello", "extra": 1}"#,
        )
        .unwrap_err();
        assert!(att_err.to_string().contains("unknown field"));

        let obj_req_err = serde_json::from_str::<InterchangeObjectPostReq>(
            r#"{"id": "o1", "unexpected": true}"#,
        )
        .unwrap_err();
        assert!(obj_req_err.to_string().contains("unknown field"));

        let evt_req_err = serde_json::from_str::<InterchangeEventPostReq>(
            r#"{"object_id": "o1", "unexpected": true}"#,
        )
        .unwrap_err();
        assert!(evt_req_err.to_string().contains("unknown field"));

        let exp_req_err = serde_json::from_str::<InterchangeExportReq>(
            r#"{"out_dir": "out", "unexpected": true}"#,
        )
        .unwrap_err();
        assert!(exp_req_err.to_string().contains("unknown field"));

        let imp_req_err = serde_json::from_str::<InterchangeImportReq>(
            r#"{"in_dir": "in", "unexpected": true}"#,
        )
        .unwrap_err();
        assert!(imp_req_err.to_string().contains("unknown field"));

        let nexp_err = serde_json::from_str::<NativeExportReq>(
            r#"{"out_dir": "out", "unexpected": true}"#,
        )
        .unwrap_err();
        assert!(nexp_err.to_string().contains("unknown field"));

        let nimp_err = serde_json::from_str::<NativeImportReq>(
            r#"{"archive": {}, "signature": "sig", "pubkey": "pk", "unexpected": true}"#,
        )
        .unwrap_err();
        assert!(nimp_err.to_string().contains("unknown field"));
    }
}
