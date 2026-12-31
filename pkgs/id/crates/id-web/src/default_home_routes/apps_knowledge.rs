//! Notion workspace & importer, Obsidian vault & `#17070`/`#1369` editor,
//! and Core Graph D2 transclusion (`A1–A10` + live/snapshot) routes.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{PoisonError, RwLock};

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use id_core::graph::link_display::{GraphData, LinkData, ObjectData, Readers};
use id_store::note_checkpoints::NoteRole;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::AppState;
use crate::default_home::escape_json_for_script;
use crate::markdown::{ConversionError, prosemirror_to_markdown};
use crate::templates::html_escape;

use super::NS_KNOWLEDGE;
use super::apps_common::{
    blake3_hex, evaluate_effective_role, evaluate_read_authority, html_nosniff, json_nosniff,
    sha256_hex,
};

mod notion;

use notion::*;

const MAX_DELEGATED_GRANT_SECS: i64 = 7 * 86_400;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct NotionPage {
    owner: String,
    #[serde(default)]
    object_policy: Option<Value>,
    #[serde(default)]
    owner_user_default: Option<Value>,
    raw: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct NotionDb {
    #[serde(default)]
    rows: Vec<Value>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct NotionState {
    #[serde(default)]
    pages: HashMap<String, NotionPage>,
    #[serde(default)]
    databases: HashMap<String, NotionDb>,
    #[serde(default)]
    imported_by_external_id: HashMap<String, (String, Value)>,
    #[serde(default)]
    items: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ObsidianNote {
    id: String,
    owner: String,
    #[serde(default)]
    object_policy: Option<Value>,
    content: String,
    ast: Value,
    #[serde(default)]
    links: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct InnerEmbedSpec {
    link_id: String,
    target_id: String,
    kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CoreGraphObject {
    id: String,
    title: String,
    body: String,
    owner: String,
    area: String,
    #[serde(default)]
    object_policy: Option<Value>,
    #[serde(default)]
    managers: Vec<String>,
    #[serde(default)]
    inner_embeds: Vec<InnerEmbedSpec>,
    version: String,
    #[serde(default)]
    nests: Vec<String>,
    #[serde(default)]
    pinned_snapshot_body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CoreGraphCollection {
    id: String,
    owner: String,
    area: String,
    #[serde(default)]
    managers: Vec<String>,
    #[serde(default)]
    members: Vec<String>,
}

/// A typed link between two core-graph objects, hung off its source.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct CoreGraphLink {
    id: String,
    verb: String,
    source: String,
    target: String,
    author: String,
}

/// The D3 verbs the core graph keeps as links of their own. `embed` and
/// `nest` have their own homes (an object's inner embeds, a collection's
/// members), so they are not taken here.
pub(crate) const CORE_GRAPH_LINK_VERBS: [&str; 5] =
    ["reply", "quote", "mention", "attach", "supersede"];

/// What a change touched, so a reader of the journal sees only changes to
/// what they may read now.
#[derive(Debug, Clone, Serialize, Deserialize)]
enum CoreGraphChangeOf {
    /// An object or a collection, by its own id.
    Item,
    /// A typed link, seen by whoever may read its source.
    Link { source: String },
}

/// One entry of the core graph's change journal.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct CoreGraphChange {
    seq: u64,
    id: String,
    what: String,
    of: CoreGraphChangeOf,
}

/// The most changes the journal keeps; older ones fall off the front.
const CORE_GRAPH_JOURNAL_CAP: usize = 4096;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct CoreGraphState {
    #[serde(default)]
    objects: HashMap<String, CoreGraphObject>,
    #[serde(default)]
    collections: HashMap<String, CoreGraphCollection>,
    #[serde(default)]
    links: HashMap<String, CoreGraphLink>,
    /// Recent changes, oldest first, for "what changed" discovery.
    #[serde(default)]
    journal: VecDeque<CoreGraphChange>,
    #[serde(default)]
    next_seq: u64,
}

impl CoreGraphState {
    /// Record that `id` changed. Sequence numbers start at 1 and only grow.
    fn note_change(&mut self, id: &str, what: &str, of: CoreGraphChangeOf) {
        self.next_seq += 1;
        self.journal.push_back(CoreGraphChange {
            seq: self.next_seq,
            id: id.to_owned(),
            what: what.to_owned(),
            of,
        });
        while self.journal.len() > CORE_GRAPH_JOURNAL_CAP {
            self.journal.pop_front();
        }
    }

    /// Whether `viewer` may see a journal entry: the item as it is now, or
    /// the link's source as it is now.
    fn change_visible(&self, change: &CoreGraphChange, viewer: &str) -> bool {
        match &change.of {
            CoreGraphChangeOf::Item => self.source_readable(&change.id, viewer),
            CoreGraphChangeOf::Link { source } => {
                self.links.contains_key(&change.id) && self.source_readable(source, viewer)
            }
        }
    }

    /// Whether `viewer` may see what hangs off `id`: a readable object, or
    /// any collection (collections are containers anyone may see).
    fn source_readable(&self, id: &str, viewer: &str) -> bool {
        match self.objects.get(id) {
            Some(obj) => can_read_cg_object(obj, viewer),
            None => self.collections.contains_key(id),
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct KnowledgeStateSnap {
    #[serde(default)]
    notion: NotionState,
    #[serde(default)]
    obsidian: HashMap<String, ObsidianNote>,
    #[serde(default)]
    core_graph: CoreGraphState,
}

/// Per-`AppState` mutable state for Notion, Obsidian, and Core Graph.
#[derive(Debug, Default)]
pub(crate) struct KnowledgeState {
    notion: RwLock<NotionState>,
    obsidian: RwLock<HashMap<String, ObsidianNote>>,
    core_graph: RwLock<CoreGraphState>,
}
/// Result of resolving a D5 graph focus object against `CoreGraphState` via `id_store::read_authority`.
#[derive(Debug)]
pub(crate) enum D5FocusAccess {
    /// Focus exists in `CoreGraphState` and is readable by the viewer.
    Readable {
        title: String,
        readable_neighbors: Vec<(String, String)>,
    },
    /// Focus exists in `CoreGraphState` but is NOT readable by the viewer.
    Denied,
    /// Focus does not exist in `CoreGraphState`.
    NotFound,
}

impl KnowledgeState {
    /// Snapshot this state namespace as JSON bytes for ACID persistence.
    pub(crate) fn snapshot_json_bytes(&self) -> Result<Vec<u8>, serde_json::Error> {
        let notion = self
            .notion
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let obsidian = self
            .obsidian
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let core_graph = self
            .core_graph
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        serde_json::to_vec(&KnowledgeStateSnap {
            notion,
            obsidian,
            core_graph,
        })
    }

    /// Hydrate this state namespace from persisted JSON bytes.
    pub(crate) fn from_persisted_bytes(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let snap: KnowledgeStateSnap = serde_json::from_slice(bytes)?;
        Ok(Self {
            notion: RwLock::new(snap.notion),
            obsidian: RwLock::new(snap.obsidian),
            core_graph: RwLock::new(snap.core_graph),
        })
    }

    /// Ensure a Core Graph document exists (used by `/api/talk/post`).
    ///
    /// Returns `true` iff a new placeholder document was inserted.
    pub(crate) fn ensure_core_graph_doc(&self, id: &str) -> bool {
        let mut cg = self
            .core_graph
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if cg.objects.contains_key(id) {
            return false;
        }
        cg.objects.insert(
            id.to_owned(),
            CoreGraphObject {
                id: id.to_owned(),
                title: format!("Document {id}"),
                body: String::new(),
                owner: "alice".to_owned(),
                area: "area:public".to_owned(),
                object_policy: Some(Value::String("public".to_owned())),
                managers: vec!["alice".to_owned()],
                inner_embeds: Vec::new(),
                version: "v1".to_owned(),
                nests: Vec::new(),
                pinned_snapshot_body: String::new(),
            },
        );
        true
    }

    /// The core graph as D5 link-display input for one viewer. Objects the
    /// viewer may read sit in an area everyone reads and the rest in an
    /// area no one reads, so the frame builder hides them and any link that
    /// touches them. Inner embeds become `embed` links. Collections are
    /// containers anyone may see (as their routes already answer): each
    /// member is linked to its collection by a `nest` link, so organising
    /// shows in the frame while unreadable members stay hidden.
    pub(crate) fn d5_link_graph(&self, viewer: &str) -> GraphData {
        const READABLE: &str = "d5:readable";
        const HIDDEN: &str = "d5:hidden";
        let cg = self
            .core_graph
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let area = |readable: bool| if readable { READABLE } else { HIDDEN }.to_owned();
        let present = |text: &str| (!text.is_empty()).then(|| text.to_owned());
        let mut objects = Vec::new();
        let mut links = Vec::new();
        for obj in cg.objects.values() {
            let readable = can_read_cg_object(obj, viewer);
            objects.push(ObjectData {
                object_id: obj.id.clone(),
                kind: "note".to_owned(),
                author: obj.owner.clone(),
                area: area(readable),
                created_claim: String::new(),
                title: present(&obj.title),
                body: present(&obj.body),
            });
            for embed in &obj.inner_embeds {
                links.push(LinkData {
                    object_id: embed.link_id.clone(),
                    verb: "embed".to_owned(),
                    source: obj.id.clone(),
                    target: embed.target_id.clone(),
                    author: obj.owner.clone(),
                    area: area(readable),
                    created_claim: String::new(),
                });
            }
        }
        let mut collections: Vec<&CoreGraphCollection> = cg.collections.values().collect();
        collections.sort_by(|a, b| a.id.cmp(&b.id));
        for col in collections {
            if !cg.objects.contains_key(&col.id) {
                objects.push(ObjectData {
                    object_id: col.id.clone(),
                    kind: "collection".to_owned(),
                    author: col.owner.clone(),
                    area: area(true),
                    created_claim: String::new(),
                    title: None,
                    body: None,
                });
            }
            let mut seen = HashSet::new();
            for member in &col.members {
                if !seen.insert(member.as_str()) {
                    continue;
                }
                links.push(LinkData {
                    object_id: format!("{}#member:{member}", col.id),
                    verb: "nest".to_owned(),
                    source: member.clone(),
                    target: col.id.clone(),
                    author: col.owner.clone(),
                    area: area(true),
                    created_claim: String::new(),
                });
            }
        }
        let mut typed: Vec<&CoreGraphLink> = cg.links.values().collect();
        typed.sort_by(|a, b| a.id.cmp(&b.id));
        for link in typed {
            links.push(LinkData {
                object_id: link.id.clone(),
                verb: link.verb.clone(),
                source: link.source.clone(),
                target: link.target.clone(),
                author: link.author.clone(),
                area: area(cg.source_readable(&link.source, viewer)),
                created_claim: String::new(),
            });
        }
        let areas = BTreeMap::from([
            (READABLE.to_owned(), Readers::Everyone("public".to_owned())),
            (HIDDEN.to_owned(), Readers::Only(Vec::new())),
        ]);
        GraphData {
            areas,
            objects,
            links,
        }
    }

    /// Take in what a D4 bundle carried as private copies owned by `actor`.
    ///
    /// Each object becomes a note (or a collection, for `kind: collection`)
    /// that only `actor` may read or organise: a bundle carries what its
    /// exporter could see, never who else may see it, so nothing imported is
    /// shared until its new owner shares it. An id already in the core graph
    /// is kept as it is and never overwritten. A `nest` link into an imported
    /// collection becomes one of its members, an `embed` link from an
    /// imported object becomes one of its live embeds, and a typed link the
    /// core graph keeps (`reply`, `quote`, `mention`, `attach`, `supersede`)
    /// from an imported object becomes the importer's link. Any other link,
    /// or one hung off something not imported, is reported as not kept.
    /// Entries must already be checked: objects have a string `object_id`,
    /// links a string `object_id`, `verb`, `source` and `target`.
    pub(crate) fn import_d5_entries(
        &self,
        actor: &str,
        objects: &[Value],
        links: &[Value],
    ) -> Value {
        const IMPORTED_AREA: &str = "area:imported";
        let text = |v: &Value, key: &str| {
            v.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let mut cg = self
            .core_graph
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let mut imported: Vec<String> = Vec::new();
        let mut kept_existing: Vec<String> = Vec::new();
        let mut new_ids: HashSet<String> = HashSet::new();
        for obj in objects {
            let id = text(obj, "object_id");
            if new_ids.contains(&id)
                || cg.objects.contains_key(&id)
                || cg.collections.contains_key(&id)
            {
                kept_existing.push(id);
                continue;
            }
            if obj.get("kind").and_then(Value::as_str) == Some("collection") {
                cg.collections.insert(
                    id.clone(),
                    CoreGraphCollection {
                        id: id.clone(),
                        owner: actor.to_owned(),
                        area: IMPORTED_AREA.to_owned(),
                        managers: vec![actor.to_owned()],
                        members: Vec::new(),
                    },
                );
            } else {
                let body = text(obj, "body");
                cg.objects.insert(
                    id.clone(),
                    CoreGraphObject {
                        id: id.clone(),
                        title: text(obj, "title"),
                        body: body.clone(),
                        owner: actor.to_owned(),
                        area: IMPORTED_AREA.to_owned(),
                        object_policy: Some(Value::String("private".to_owned())),
                        managers: vec![actor.to_owned()],
                        inner_embeds: Vec::new(),
                        version: "v1".to_owned(),
                        nests: Vec::new(),
                        pinned_snapshot_body: body,
                    },
                );
            }
            cg.note_change(&id, "imported", CoreGraphChangeOf::Item);
            new_ids.insert(id.clone());
            imported.push(id);
        }
        let mut links_kept: Vec<String> = Vec::new();
        let mut links_not_kept: Vec<Value> = Vec::new();
        for link in links {
            let id = text(link, "object_id");
            let verb = text(link, "verb");
            let source = text(link, "source");
            let target = text(link, "target");
            let kept = match verb.as_str() {
                "nest" if new_ids.contains(&target) => {
                    cg.collections.get_mut(&target).is_some_and(|col| {
                        if !col.members.contains(&source) {
                            col.members.push(source.clone());
                        }
                        true
                    })
                }
                "embed" if new_ids.contains(&source) => {
                    cg.objects.get_mut(&source).is_some_and(|o| {
                        o.inner_embeds.push(InnerEmbedSpec {
                            link_id: id.clone(),
                            target_id: target.clone(),
                            kind: "live".to_owned(),
                        });
                        true
                    })
                }
                v if CORE_GRAPH_LINK_VERBS.contains(&v)
                    && new_ids.contains(&source)
                    && !cg.links.contains_key(&id)
                    && !cg.objects.contains_key(&id)
                    && !cg.collections.contains_key(&id) =>
                {
                    cg.links.insert(
                        id.clone(),
                        CoreGraphLink {
                            id: id.clone(),
                            verb: verb.clone(),
                            source: source.clone(),
                            target: target.clone(),
                            author: actor.to_owned(),
                        },
                    );
                    cg.note_change(
                        &id,
                        "linked",
                        CoreGraphChangeOf::Link {
                            source: source.clone(),
                        },
                    );
                    true
                }
                _ => false,
            };
            if kept {
                links_kept.push(id);
            } else {
                links_not_kept.push(json!({ "id": id, "verb": verb }));
            }
        }
        json!({
            "imported": imported,
            "kept_existing": kept_existing,
            "links_kept": links_kept,
            "links_not_kept": links_not_kept,
        })
    }

    /// Resolve D5 focus access and collect any denied inline node IDs in a single read lock.
    pub(crate) fn d5_resolve_query(
        &self,
        focus: &str,
        viewer: &str,
        candidate_ids: &[&str],
    ) -> (D5FocusAccess, HashSet<String>) {
        let cg = self
            .core_graph
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let access = match cg.objects.get(focus) {
            None => D5FocusAccess::NotFound,
            Some(obj) if !can_read_cg_object(obj, viewer) => D5FocusAccess::Denied,
            Some(obj) => {
                let readable_neighbors = obj
                    .inner_embeds
                    .iter()
                    .filter_map(|e| {
                        let target = cg.objects.get(&e.target_id)?;
                        can_read_cg_object(target, viewer)
                            .then(|| (target.id.clone(), target.title.clone()))
                    })
                    .collect();
                D5FocusAccess::Readable {
                    title: obj.title.clone(),
                    readable_neighbors,
                }
            }
        };
        let denied_ids: HashSet<String> = candidate_ids
            .iter()
            .filter(|id| {
                cg.objects
                    .get(**id)
                    .is_some_and(|obj| !can_read_cg_object(obj, viewer))
            })
            .map(|id| (*id).to_owned())
            .collect();
        (access, denied_ids)
    }

    /// Look up a Core Graph object snapshot by ID for stateful D2 grant minting.
    pub(crate) fn d2_lookup_object(&self, object_id: &str) -> Option<D2ObjectSnapshot> {
        let cg = self
            .core_graph
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        cg.objects.get(object_id).map(cg_object_to_d2_snapshot)
    }

    /// Inspect D2 transclusion slots for `note_id`, checking `viewer`'s read authority
    /// on the outer note and each direct/nested embed target.
    /// Returns `None` when `note_id` does not exist OR is unreadable by `viewer`.
    pub(crate) fn d2_inspect_note_embeds(
        &self,
        note_id: &str,
        viewer: &str,
    ) -> Option<(String, Vec<D2SlotContext>)> {
        let cg = self
            .core_graph
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let note = cg.objects.get(note_id)?;
        if !can_read_cg_object(note, viewer) {
            return None;
        }
        let mut slots = Vec::with_capacity(note.inner_embeds.len());
        for embed in &note.inner_embeds {
            let target_obj = cg.objects.get(&embed.target_id);
            let target = target_obj.map(cg_object_to_d2_snapshot);
            let viewer_can_read = target_obj.is_some_and(|t| can_read_cg_object(t, viewer));
            let nested_targets = target_obj
                .map(|t| {
                    t.inner_embeds
                        .iter()
                        .map(|inner| {
                            let inner_obj = cg.objects.get(&inner.target_id);
                            let snap = inner_obj.map(cg_object_to_d2_snapshot);
                            let can_read =
                                inner_obj.is_some_and(|io| can_read_cg_object(io, viewer));
                            (snap, can_read)
                        })
                        .collect()
                })
                .unwrap_or_default();
            slots.push(D2SlotContext {
                target,
                viewer_can_read,
                nested_targets,
            });
        }
        Some((note.owner.clone(), slots))
    }
}

/// Core Graph object snapshot metadata used for stateful D2 transclusion grants.
#[derive(Debug, Clone)]
pub(crate) struct D2ObjectSnapshot {
    /// Target object identifier.
    pub id: String,
    /// Target object title.
    pub title: String,
    /// Current live body.
    pub body: String,
    /// Immutable snapshot body captured at pin time.
    pub pinned_snapshot_body: String,
    /// Current version string.
    pub version: String,
    /// Object owner identity.
    pub owner: String,
    /// Manager identities authorized to mint delegated snapshot grants.
    pub managers: Vec<String>,
    /// Exact BLAKE3-256 hex digest of `pinned_snapshot_body`.
    pub pinned_hash: String,
}

/// Per-embed-slot inspection context returned to the D2 transclusion route.
#[derive(Debug, Clone)]
pub(crate) struct D2SlotContext {
    /// Resolved target object metadata, if present.
    pub target: Option<D2ObjectSnapshot>,
    /// Whether `viewer` has direct read authority on `target`.
    pub viewer_can_read: bool,
    /// Direct read evaluation of any 1-level nested embeds inside `target`.
    pub nested_targets: Vec<(Option<D2ObjectSnapshot>, bool)>,
}

fn cg_object_to_d2_snapshot(obj: &CoreGraphObject) -> D2ObjectSnapshot {
    D2ObjectSnapshot {
        id: obj.id.clone(),
        title: obj.title.clone(),
        body: obj.body.clone(),
        pinned_snapshot_body: obj.pinned_snapshot_body.clone(),
        version: obj.version.clone(),
        owner: obj.owner.clone(),
        managers: obj.managers.clone(),
        pinned_hash: blake3_hex(obj.pinned_snapshot_body.as_bytes()),
    }
}

/// Build the Notion, Obsidian, and Core Graph router.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        // Workspace Pages (canonical) + Notion (compatibility alias)
        .route(
            "/api/workspace-pages/page",
            get(api_notion_page_get).post(api_notion_page_post),
        )
        .route("/api/workspace-pages/db", post(api_notion_db))
        .route("/api/workspace-pages/db/query", post(api_notion_db_query))
        .route("/api/workspace-pages/import", post(api_notion_import))
        .route(
            "/api/notion/page",
            get(api_notion_page_get).post(api_notion_page_post),
        )
        .route("/api/notion/db", post(api_notion_db))
        .route("/api/notion/db/query", post(api_notion_db_query))
        .route("/api/notion/import", post(api_notion_import))
        // Vault (canonical) + Obsidian (compatibility alias)
        .route("/vault/editor", get(obsidian_editor_page))
        .route(
            "/api/vault/notes/{id}",
            get(api_obsidian_note_get).post(api_obsidian_note_post),
        )
        .route("/api/vault/backlinks", get(api_obsidian_backlinks))
        .route("/obsidian/editor", get(obsidian_editor_page))
        .route(
            "/api/obsidian/notes/{id}",
            get(api_obsidian_note_get).post(api_obsidian_note_post),
        )
        .route("/api/obsidian/backlinks", get(api_obsidian_backlinks))
        // Core Graph
        .route(
            "/api/core-graph/object",
            get(api_core_graph_object_get).post(api_core_graph_object_post),
        )
        .route("/api/core-graph/edit", post(api_core_graph_edit))
        .route(
            "/api/core-graph/collection",
            post(api_core_graph_collection),
        )
        .route(
            "/api/core-graph/collection/add",
            post(api_core_graph_collection_add),
        )
        .route("/api/core-graph/link", post(api_core_graph_link))
        .route("/api/core-graph/backlinks", get(api_core_graph_backlinks))
        .route("/api/core-graph/changes", get(api_core_graph_changes))
        .route("/api/core-graph/direct", get(api_core_graph_direct))
        .route("/api/core-graph/compose", get(api_core_graph_compose))
        .route(
            "/api/core-graph/transclude",
            post(api_core_graph_transclude),
        )
}

// =============================================================================
// Obsidian Vault & `#17070` / `#1369` Editor
// =============================================================================

/// Parse Obsidian Markdown into a `ProseMirror` AST while preserving `#1369`
/// frontmatter placement rules, mid-document/unclosed `---` as `horizontal_rule`,
/// `[[wikilinks]]`, and `#tags`.
pub(crate) fn parse_obsidian_markdown(content: &str) -> (Value, Vec<String>, Vec<String>) {
    let lines: Vec<&str> = content.split('\n').collect();
    let mut nodes: Vec<Value> = Vec::new();
    let mut idx = 0usize;

    if lines
        .first()
        .is_some_and(|l| l.trim_end_matches('\r') == "---")
    {
        let closing = lines
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, l)| l.trim_end_matches('\r') == "---")
            .map(|(i, _)| i);
        if let Some(end_idx) = closing {
            let raw_fm = lines[1..end_idx].join("\n");
            nodes.push(json!({
                "type": "front_matter",
                "raw": raw_fm,
                "attrs": { "text": raw_fm },
            }));
            idx = end_idx + 1;
        }
    }

    let mut para_buf: Vec<&str> = Vec::new();
    let flush_para = |buf: &mut Vec<&str>, out: &mut Vec<Value>| {
        if !buf.is_empty() {
            let joined = buf.join("\n");
            if !joined.trim().is_empty() {
                out.push(json!({
                    "type": "paragraph",
                    "content": [{ "type": "text", "text": joined }],
                }));
            }
            buf.clear();
        }
    };

    while idx < lines.len() {
        let line = lines[idx].trim_end_matches('\r');
        if line.trim() == "---" {
            flush_para(&mut para_buf, &mut nodes);
            nodes.push(json!({ "type": "horizontal_rule" }));
        } else if line.trim().is_empty() {
            flush_para(&mut para_buf, &mut nodes);
        } else {
            para_buf.push(line);
        }
        idx += 1;
    }
    flush_para(&mut para_buf, &mut nodes);

    let wikilinks = extract_wikilinks(content);
    let mut tags = Vec::new();
    for tok in content.split_whitespace() {
        if let Some(rest) = tok.strip_prefix('#') {
            let tag: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            if !tag.is_empty() && !tags.contains(&tag) {
                tags.push(tag);
            }
        }
    }

    (json!({ "type": "doc", "content": nodes }), wikilinks, tags)
}

/// Extract all `[[wikilink]]` targets in order of appearance.
pub(crate) fn extract_wikilinks(text: &str) -> Vec<String> {
    let mut links = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else {
            break;
        };
        let target = after[..end].trim();
        if !target.is_empty() {
            links.push(target.to_owned());
        }
        rest = &after[end + 2..];
    }
    links
}

#[derive(Debug, Deserialize)]
struct ObsidianEditorQuery {
    doc: Option<String>,
    actor: Option<String>,
}

async fn obsidian_editor_page(
    State(state): State<AppState>,
    Query(query): Query<ObsidianEditorQuery>,
) -> Response {
    let doc_id = query
        .doc
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("untitled");
    let actor = query.actor.as_deref().unwrap_or("anon");
    let server_deny = Value::String("deny".to_owned());
    let kn = &state.default_home.routes_state().knowledge;
    let initial_content = {
        let notes = kn.obsidian.read().unwrap_or_else(PoisonError::into_inner);
        if let Some(note) = notes.get(doc_id) {
            let dec = evaluate_read_authority(
                &note.owner,
                note.object_policy.as_ref(),
                None,
                Some(&server_deny),
                actor,
            );
            if !dec.allowed {
                return html_nosniff(
                    StatusCode::FORBIDDEN,
                    "<!doctype html>\n<html lang=\"en\">\n<head><meta charset=\"utf-8\"><title>Access Denied</title></head>\n<body><main><h1>Access Denied</h1><p>This note is unavailable.</p></main></body>\n</html>\n".to_owned(),
                );
            }
            note.content.clone()
        } else {
            String::new()
        }
    };

    let doc_id_json = escape_json_for_script(
        &serde_json::to_string(doc_id).unwrap_or_else(|_err| "\"untitled\"".to_owned()),
    );
    let initial_json = escape_json_for_script(
        &serde_json::to_string(&initial_content).unwrap_or_else(|_err| "\"\"".to_owned()),
    );

    let html = format!(
        "<!doctype html>\n\
<html lang=\"en\">\n\
<head>\n\
  <meta charset=\"utf-8\">\n\
  <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
  <title>Vault — {safe_doc}</title>\n\
</head>\n\
<body>\n\
  <main id=\"editor-container\" data-doc=\"{safe_doc}\">\n\
    <h1>Vault — {safe_doc}</h1>\n\
    <textarea id=\"editor-input\" rows=\"12\" cols=\"72\">{safe_content}</textarea>\n\
    <div>\n\
      <button id=\"save-btn\" type=\"button\" disabled>Save</button>\n\
      <span id=\"draft-status\">init</span>\n\
      <span id=\"save-status\">idle</span>\n\
    </div>\n\
  </main>\n\
  <script>\n\
(function () {{\n\
  var docId = {doc_id_json};\n\
  var initialContent = {initial_json};\n\
  var storageKey = 'id_offline_draft:' + docId;\n\
  var input = document.getElementById('editor-input');\n\
  var saveBtn = document.getElementById('save-btn');\n\
  var draftStatus = document.getElementById('draft-status');\n\
  var saveStatus = document.getElementById('save-status');\n\
  function enableSave() {{\n\
    if (!saveBtn) return;\n\
    saveBtn.disabled = false;\n\
    saveBtn.removeAttribute('disabled');\n\
  }}\n\
  var recovered = null;\n\
  try {{\n\
    recovered = localStorage.getItem(storageKey);\n\
  }} catch (_e) {{\n\
    recovered = null;\n\
  }}\n\
  if (recovered !== null) {{\n\
    input.value = recovered;\n\
    draftStatus.textContent = 'offline-draft-restored';\n\
  }} else {{\n\
    input.value = initialContent;\n\
    draftStatus.textContent = 'clean';\n\
  }}\n\
  enableSave();\n\
  input.addEventListener('input', function () {{\n\
    enableSave();\n\
  }});\n\
  saveBtn.addEventListener('click', function () {{\n\
    var text = input.value;\n\
    saveStatus.textContent = 'saving';\n\
    fetch('/api/obsidian/notes/' + encodeURIComponent(docId), {{\n\
      method: 'POST',\n\
      headers: {{ 'content-type': 'application/json' }},\n\
      body: JSON.stringify({{ content: text }})\n\
    }})\n\
      .then(function (resp) {{\n\
        if (!resp.ok) throw new Error('http_' + resp.status);\n\
        try {{ localStorage.removeItem(storageKey); }} catch (_e) {{}}\n\
        draftStatus.textContent = 'synced';\n\
        saveStatus.textContent = 'saved';\n\
      }})\n\
      .catch(function () {{\n\
        try {{ localStorage.setItem(storageKey, text); }} catch (_e) {{}}\n\
        draftStatus.textContent = 'offline-draft-saved';\n\
        saveStatus.textContent = 'offline';\n\
      }})\n\
      .finally(function () {{\n\
        enableSave();\n\
      }});\n\
  }});\n\
}})();\n\
  </script>\n\
</body>\n\
</html>\n",
        safe_doc = html_escape(doc_id),
        safe_content = html_escape(&initial_content),
    );
    html_nosniff(StatusCode::OK, html)
}

#[derive(Debug, Deserialize)]
struct ObsidianActorQuery {
    actor: Option<String>,
}

async fn api_obsidian_note_get(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ObsidianActorQuery>,
) -> Response {
    let actor = query.actor.as_deref().unwrap_or("alice");
    let kn = &state.default_home.routes_state().knowledge;
    let notes = kn.obsidian.read().unwrap_or_else(PoisonError::into_inner);
    let Some(note) = notes.get(&id) else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "not_found" }),
        );
    };
    let server_deny = Value::String("deny".to_owned());
    let dec = evaluate_read_authority(
        &note.owner,
        note.object_policy.as_ref(),
        None,
        Some(&server_deny),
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
            "id": note.id,
            "content": note.content,
            "ast": note.ast,
            "links": note.links,
            "tags": note.tags,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct ObsidianNotePostReq {
    content: Option<String>,
    ast: Option<Value>,
    owner: Option<String>,
    object_policy: Option<Value>,
    actor: Option<String>,
}

async fn api_obsidian_note_post(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ObsidianNotePostReq>,
) -> Response {
    if let Some(ast) = req.ast {
        match prosemirror_to_markdown(&ast) {
            Ok(serialized) => {
                return json_nosniff(
                    StatusCode::OK,
                    json!({ "ok": true, "id": id, "content": serialized }),
                );
            }
            Err(ConversionError::MisplacedNode { .. }) => {
                return json_nosniff(
                    StatusCode::BAD_REQUEST,
                    json!({ "ok": false, "error": "MisplacedNode" }),
                );
            }
            Err(err) => {
                return json_nosniff(
                    StatusCode::BAD_REQUEST,
                    json!({ "ok": false, "error": err.to_string() }),
                );
            }
        }
    }

    let content = req.content.unwrap_or_default();
    let (ast, links, tags) = parse_obsidian_markdown(&content);
    if let Err(ConversionError::MisplacedNode { .. }) = prosemirror_to_markdown(&ast) {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "MisplacedNode" }),
        );
    }

    {
        let kn = &state.default_home.routes_state().knowledge;
        let mut notes = kn.obsidian.write().unwrap_or_else(PoisonError::into_inner);
        let server_deny = Value::String("deny".to_owned());
        let (owner, object_policy) = if let Some(existing) = notes.get(&id) {
            let caller = req.actor.as_deref().unwrap_or("anon");
            let role = evaluate_effective_role(
                &existing.owner,
                existing.object_policy.as_ref(),
                None,
                Some(&server_deny),
                caller,
            );
            let can_write =
                existing.owner == caller || matches!(role, Some(NoteRole::Write | NoteRole::Admin));
            if !can_write {
                return json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({ "ok": false, "error": "access_denied" }),
                );
            }
            let owner_changed = req
                .owner
                .as_deref()
                .is_some_and(|o| o != existing.owner.as_str());
            let policy_changed = req
                .object_policy
                .as_ref()
                .is_some_and(|p| existing.object_policy.as_ref() != Some(p));
            if existing.owner != caller && (owner_changed || policy_changed) {
                return json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({ "ok": false, "error": "access_denied" }),
                );
            }
            (
                req.owner.unwrap_or_else(|| existing.owner.clone()),
                req.object_policy.or_else(|| existing.object_policy.clone()),
            )
        } else {
            (
                req.owner.unwrap_or_else(|| "alice".to_owned()),
                req.object_policy
                    .or_else(|| Some(Value::String("public".to_owned()))),
            )
        };
        let note = ObsidianNote {
            id: id.clone(),
            owner,
            object_policy,
            content: content.clone(),
            ast: ast.clone(),
            links: links.clone(),
            tags: tags.clone(),
        };
        notes.insert(id.clone(), note);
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
        json!({
            "ok": true,
            "id": id,
            "content": content,
            "ast": ast,
            "links": links,
            "tags": tags,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct ObsidianBacklinksQuery {
    target: String,
    actor: Option<String>,
}

async fn api_obsidian_backlinks(
    State(state): State<AppState>,
    Query(query): Query<ObsidianBacklinksQuery>,
) -> Response {
    let actor = query.actor.as_deref().unwrap_or("alice");
    let server_deny = Value::String("deny".to_owned());
    let kn = &state.default_home.routes_state().knowledge;
    let notes = kn.obsidian.read().unwrap_or_else(PoisonError::into_inner);
    let mut backlinks: Vec<String> = notes
        .values()
        .filter(|note| {
            note.links.iter().any(|l| l == &query.target)
                && evaluate_read_authority(
                    &note.owner,
                    note.object_policy.as_ref(),
                    None,
                    Some(&server_deny),
                    actor,
                )
                .allowed
        })
        .map(|note| note.id.clone())
        .collect();
    backlinks.sort();
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "target": query.target,
            "backlinks": backlinks,
        }),
    )
}

// =============================================================================
// Core Graph (`/api/core-graph/*`, D2 A1-A10 + T3-13 Cobweb Live/Snapshot)
// =============================================================================

#[derive(Debug, Deserialize)]
struct CoreGraphObjPostReq {
    id: String,
    title: Option<String>,
    body: Option<String>,
    owner: Option<String>,
    area: Option<String>,
    object_policy: Option<Value>,
    managers: Option<Vec<String>>,
    inner_embeds: Option<Vec<Value>>,
    version: Option<String>,
    nests: Option<Vec<String>>,
    pinned_snapshot_body: Option<String>,
    actor: Option<String>,
}

async fn api_core_graph_object_post(
    State(state): State<AppState>,
    Json(req): Json<CoreGraphObjPostReq>,
) -> Response {
    let id = req.id.trim();
    if id.is_empty() {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "invalid_id" }),
        );
    }
    {
        let kn = &state.default_home.routes_state().knowledge;
        let mut cg = kn
            .core_graph
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let existing = cg.objects.get(id).cloned();
        if let Some(ref existing) = existing {
            let caller = req.actor.as_deref().unwrap_or("outsider");
            let is_manager =
                existing.owner == caller || existing.managers.iter().any(|m| m == caller);
            if !can_write_cg_object(existing, caller) {
                return json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({ "ok": false, "error": "write_forbidden" }),
                );
            }
            let owner_changed = req
                .owner
                .as_deref()
                .is_some_and(|o| o != existing.owner.as_str());
            let managers_changed = req
                .managers
                .as_ref()
                .is_some_and(|m| m != &existing.managers);
            let policy_changed = req
                .object_policy
                .as_ref()
                .is_some_and(|p| existing.object_policy.as_ref() != Some(p));
            if !is_manager && (owner_changed || managers_changed || policy_changed) {
                return json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({ "ok": false, "error": "write_forbidden" }),
                );
            }
        }
        let inner_embeds: Vec<InnerEmbedSpec> = match req.inner_embeds {
            Some(list) => list
                .into_iter()
                .map(|v| InnerEmbedSpec {
                    link_id: v
                        .get("link_id")
                        .and_then(Value::as_str)
                        .unwrap_or("inner")
                        .to_owned(),
                    target_id: v
                        .get("target_id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    kind: v
                        .get("kind")
                        .and_then(Value::as_str)
                        .unwrap_or("snapshot")
                        .to_owned(),
                })
                .collect(),
            None => existing
                .as_ref()
                .map(|e| e.inner_embeds.clone())
                .unwrap_or_default(),
        };
        let owner = req
            .owner
            .or_else(|| existing.as_ref().map(|e| e.owner.clone()))
            .unwrap_or_else(|| "alice".to_owned());
        let body = req
            .body
            .or_else(|| existing.as_ref().map(|e| e.body.clone()))
            .unwrap_or_default();
        let pinned_snapshot_body = req
            .pinned_snapshot_body
            .or_else(|| existing.as_ref().map(|e| e.pinned_snapshot_body.clone()))
            .unwrap_or_else(|| body.clone());
        let nests = req
            .nests
            .or_else(|| existing.as_ref().map(|e| e.nests.clone()))
            .unwrap_or_default();
        let version = req
            .version
            .or_else(|| existing.as_ref().map(|e| e.version.clone()))
            .unwrap_or_else(|| "v1".to_owned());
        let managers = req
            .managers
            .or_else(|| existing.as_ref().map(|e| e.managers.clone()))
            .unwrap_or_else(|| vec![owner.clone()]);
        let object_policy = req
            .object_policy
            .or_else(|| existing.as_ref().and_then(|e| e.object_policy.clone()))
            .or_else(|| Some(Value::String("public".to_owned())));
        let title = req
            .title
            .or_else(|| existing.as_ref().map(|e| e.title.clone()))
            .unwrap_or_else(|| id.to_owned());
        let area = req
            .area
            .or_else(|| existing.as_ref().map(|e| e.area.clone()))
            .unwrap_or_else(|| "area:public".to_owned());

        cg.objects.insert(
            id.to_owned(),
            CoreGraphObject {
                id: id.to_owned(),
                title,
                body,
                owner,
                area,
                object_policy,
                managers,
                inner_embeds,
                version,
                nests,
                pinned_snapshot_body,
            },
        );
        let what = if existing.is_some() {
            "edited"
        } else {
            "created"
        };
        cg.note_change(id, what, CoreGraphChangeOf::Item);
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
        json!({
            "ok": true,
            "id": id,
            "uri": format!("id://{id}"),
        }),
    )
}

#[derive(Debug, Deserialize)]
struct CoreGraphObjQuery {
    id: Option<String>,
    viewer: Option<String>,
}

async fn api_core_graph_object_get(
    State(state): State<AppState>,
    Query(query): Query<CoreGraphObjQuery>,
) -> Response {
    let Some(id) = query.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "status": "unavailable" }),
        );
    };
    let viewer = query.viewer.as_deref().unwrap_or("outsider");
    let kn = &state.default_home.routes_state().knowledge;
    let cg = kn.core_graph.read().unwrap_or_else(PoisonError::into_inner);
    let Some(doc) = cg.objects.get(id) else {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "status": "unavailable" }),
        );
    };
    if !can_read_cg_object(doc, viewer) {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "status": "unavailable" }),
        );
    }
    let also_in: Vec<String> = doc
        .nests
        .iter()
        .skip(1)
        .map(|n| format!("also in {n}"))
        .collect();
    let snap_digest = blake3_hex(doc.pinned_snapshot_body.as_bytes());
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "object_id": doc.id,
            "version": doc.version,
            "body": doc.body,
            "nests": doc.nests,
            "also_in": also_in,
            "cobweb_live": {
                "body": doc.body,
                "version": doc.version,
            },
            "cobweb_snapshot": {
                "body": doc.pinned_snapshot_body,
                "digest": snap_digest,
                "pinned": true,
            },
        }),
    )
}

#[derive(Debug, Deserialize)]
struct CoreGraphEditReq {
    id: Option<String>,
    body: String,
    version: Option<String>,
    actor: Option<String>,
}

async fn api_core_graph_edit(
    State(state): State<AppState>,
    Json(req): Json<CoreGraphEditReq>,
) -> Response {
    let Some(id) = req
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
    else {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "missing_id" }),
        );
    };
    let actor = req.actor.as_deref().unwrap_or("outsider");
    let version = req.version.unwrap_or_else(|| "v2".to_owned());
    {
        let kn = &state.default_home.routes_state().knowledge;
        let mut cg = kn
            .core_graph
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(doc) = cg.objects.get_mut(&id) {
            if !can_write_cg_object(doc, actor) {
                return json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({ "ok": false, "error": "write_forbidden" }),
                );
            }
            doc.body.clone_from(&req.body);
            doc.version.clone_from(&version);
            cg.note_change(&id, "edited", CoreGraphChangeOf::Item);
        } else {
            let owner = actor.to_owned();
            cg.objects.insert(
                id.clone(),
                CoreGraphObject {
                    id: id.clone(),
                    title: format!("Document {id}"),
                    body: req.body.clone(),
                    owner: owner.clone(),
                    area: "area:public".to_owned(),
                    object_policy: Some(Value::String("public".to_owned())),
                    managers: vec![owner],
                    inner_embeds: Vec::new(),
                    version: version.clone(),
                    nests: Vec::new(),
                    pinned_snapshot_body: req.body.clone(),
                },
            );
            cg.note_change(&id, "created", CoreGraphChangeOf::Item);
        }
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
        json!({
            "ok": true,
            "object_id": id,
            "version": version,
            "body": req.body,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct CoreGraphColReq {
    id: String,
    members: Option<Vec<String>>,
    owner: Option<String>,
    area: Option<String>,
    managers: Option<Vec<String>>,
    /// Who is asking. Replacing a collection that already exists needs its
    /// owner or one of its managers; a missing actor is an outsider.
    actor: Option<String>,
    /// Only start a new collection: an id already taken by a collection,
    /// an object or a link is refused with `id_taken` instead of being
    /// replaced, so a page's "start a collection" can never empty one.
    #[serde(default)]
    create_only: bool,
}

/// Whether `actor` may organise `col`: change its members or replace it.
/// Only the collection's owner and its managers may, whatever the actor can
/// read inside it.
fn can_organise_cg_collection(col: &CoreGraphCollection, actor: &str) -> bool {
    col.owner == actor || col.managers.iter().any(|m| m == actor)
}

fn organise_forbidden() -> Response {
    json_nosniff(
        StatusCode::FORBIDDEN,
        json!({ "ok": false, "error": "write_forbidden" }),
    )
}

async fn api_core_graph_collection(
    State(state): State<AppState>,
    Json(req): Json<CoreGraphColReq>,
) -> Response {
    let id = req.id.trim();
    if id.is_empty() {
        let code = if req.create_only {
            "field_required"
        } else {
            "invalid_id"
        };
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": code }),
        );
    }
    let owner = req.owner.unwrap_or_else(|| "alice".to_owned());
    let members = req.members.unwrap_or_default();
    let managers = req.managers.unwrap_or_else(|| vec![owner.clone()]);
    {
        let kn = &state.default_home.routes_state().knowledge;
        let mut cg = kn
            .core_graph
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let replacing = cg.collections.contains_key(id);
        if req.create_only
            && (replacing || cg.objects.contains_key(id) || cg.links.contains_key(id))
        {
            return json_nosniff(
                StatusCode::CONFLICT,
                json!({ "ok": false, "error": "id_taken" }),
            );
        }
        if let Some(existing) = cg.collections.get(id) {
            let actor = req.actor.as_deref().unwrap_or("outsider");
            if !can_organise_cg_collection(existing, actor) {
                return organise_forbidden();
            }
        }
        cg.collections.insert(
            id.to_owned(),
            CoreGraphCollection {
                id: id.to_owned(),
                owner,
                area: req.area.unwrap_or_else(|| "area:public".to_owned()),
                managers,
                members: members.clone(),
            },
        );
        let what = if replacing { "replaced" } else { "created" };
        cg.note_change(id, what, CoreGraphChangeOf::Item);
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
        json!({ "ok": true, "id": id, "members": members }),
    )
}

#[derive(Debug, Deserialize)]
struct CoreGraphColAddReq {
    id: String,
    member_id: String,
    /// Who is asking; only the collection's owner or a manager may add.
    actor: Option<String>,
}

async fn api_core_graph_collection_add(
    State(state): State<AppState>,
    Json(req): Json<CoreGraphColAddReq>,
) -> Response {
    let (members, added) = {
        let kn = &state.default_home.routes_state().knowledge;
        let mut cg = kn
            .core_graph
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(col) = cg.collections.get_mut(&req.id) else {
            return json_nosniff(
                StatusCode::NOT_FOUND,
                json!({ "ok": false, "error": "not_found" }),
            );
        };
        if !can_organise_cg_collection(col, req.actor.as_deref().unwrap_or("outsider")) {
            return organise_forbidden();
        }
        // Adding a member twice changes nothing.
        let added = !col.members.contains(&req.member_id);
        if added {
            col.members.push(req.member_id);
        }
        let members = col.members.clone();
        if added {
            cg.note_change(&req.id, "member_added", CoreGraphChangeOf::Item);
        }
        (members, added)
    };
    if added
        && let Err(resp) = state
            .default_home
            .persist_route_namespace(NS_KNOWLEDGE)
            .await
    {
        return resp;
    }
    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "id": req.id, "members": members }),
    )
}

#[derive(Debug, Deserialize)]
struct CoreGraphLinkReq {
    id: String,
    verb: String,
    source: String,
    target: String,
    /// Who is linking; they must be able to change the source.
    actor: Option<String>,
}

/// Hang a typed D3 link off a core-graph object or collection.
///
/// The verb must be one the core graph keeps as a link (`reply`, `quote`,
/// `mention`, `attach`, `supersede`). The source must exist and the actor
/// must be able to change it, since a link speaks for its source; the
/// target may be anything, including an id not here yet. A link id is
/// taken once and never replaced.
async fn api_core_graph_link(
    State(state): State<AppState>,
    Json(req): Json<CoreGraphLinkReq>,
) -> Response {
    let fail = |status: StatusCode, code: &str| {
        json_nosniff(status, json!({ "ok": false, "error": code }))
    };
    let Some(actor) = req
        .actor
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())
    else {
        return fail(StatusCode::BAD_REQUEST, "actor_required");
    };
    if !CORE_GRAPH_LINK_VERBS.contains(&req.verb.as_str()) {
        return fail(StatusCode::BAD_REQUEST, "verb_not_kept");
    }
    if [&req.id, &req.source, &req.target]
        .iter()
        .any(|v| v.trim().is_empty())
    {
        return fail(StatusCode::BAD_REQUEST, "field_required");
    }
    {
        let kn = &state.default_home.routes_state().knowledge;
        let mut cg = kn
            .core_graph
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let may_change_source = match cg.objects.get(&req.source) {
            Some(obj) => can_write_cg_object(obj, actor),
            None => match cg.collections.get(&req.source) {
                Some(col) => can_organise_cg_collection(col, actor),
                None => return fail(StatusCode::NOT_FOUND, "source_not_found"),
            },
        };
        if !may_change_source {
            return fail(StatusCode::FORBIDDEN, "write_forbidden");
        }
        if cg.links.contains_key(&req.id)
            || cg.objects.contains_key(&req.id)
            || cg.collections.contains_key(&req.id)
        {
            return fail(StatusCode::CONFLICT, "id_taken");
        }
        cg.links.insert(
            req.id.clone(),
            CoreGraphLink {
                id: req.id.clone(),
                verb: req.verb.clone(),
                source: req.source.clone(),
                target: req.target.clone(),
                author: actor.to_owned(),
            },
        );
        cg.note_change(
            &req.id,
            "linked",
            CoreGraphChangeOf::Link {
                source: req.source.clone(),
            },
        );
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
        json!({ "ok": true, "id": req.id, "verb": req.verb }),
    )
}

#[derive(Debug, Deserialize)]
struct CoreGraphBacklinksQuery {
    id: String,
    viewer: Option<String>,
}

/// What links here: every link into `id` whose source the viewer may read,
/// across typed links, inner embeds and collection membership, in id order.
/// A source the viewer may not read is left out without a trace, so the
/// answer says nothing about what else points at `id`.
async fn api_core_graph_backlinks(
    State(state): State<AppState>,
    Query(query): Query<CoreGraphBacklinksQuery>,
) -> Response {
    let viewer = query.viewer.as_deref().unwrap_or("outsider");
    let kn = &state.default_home.routes_state().knowledge;
    let cg = kn.core_graph.read().unwrap_or_else(PoisonError::into_inner);
    if !cg.source_readable(&query.id, viewer) {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "not_found" }),
        );
    }
    let mut found: Vec<(String, String, String)> = Vec::new();
    for link in cg.links.values() {
        if link.target == query.id && cg.source_readable(&link.source, viewer) {
            found.push((link.id.clone(), link.verb.clone(), link.source.clone()));
        }
    }
    for obj in cg.objects.values() {
        if !can_read_cg_object(obj, viewer) {
            continue;
        }
        for embed in &obj.inner_embeds {
            if embed.target_id == query.id {
                found.push((embed.link_id.clone(), "embed".to_owned(), obj.id.clone()));
            }
        }
    }
    if let Some(col) = cg.collections.get(&query.id) {
        let mut seen = HashSet::new();
        for member in &col.members {
            if seen.insert(member.as_str()) && cg.source_readable(member, viewer) {
                found.push((
                    format!("{}#member:{member}", col.id),
                    "nest".to_owned(),
                    member.clone(),
                ));
            }
        }
    }
    found.sort();
    let links: Vec<Value> = found
        .into_iter()
        .map(|(id, verb, source)| json!({ "id": id, "verb": verb, "source": source }))
        .collect();
    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "id": query.id, "links": links }),
    )
}

#[derive(Debug, Deserialize)]
struct CoreGraphChangesQuery {
    viewer: Option<String>,
    /// Return only changes after this sequence number (0 for all kept).
    since: Option<u64>,
    /// At most this many changes (default 50, at most 200).
    limit: Option<usize>,
}

/// What changed: the journal's entries after `since` that the viewer may
/// read now, oldest first. `next` is the cursor to pass as `since` next
/// time; `truncated` says older changes after `since` have fallen off the
/// journal. An entry names the item and what happened to it, never what
/// was added to it, so a collection's new member is not named here.
async fn api_core_graph_changes(
    State(state): State<AppState>,
    Query(query): Query<CoreGraphChangesQuery>,
) -> Response {
    let viewer = query.viewer.as_deref().unwrap_or("outsider");
    let since = query.since.unwrap_or(0);
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let kn = &state.default_home.routes_state().knowledge;
    let cg = kn.core_graph.read().unwrap_or_else(PoisonError::into_inner);
    let truncated = cg
        .journal
        .front()
        .is_some_and(|c| c.seq > since.saturating_add(1));
    let mut changes = Vec::new();
    let mut next = since;
    for change in cg.journal.iter().filter(|c| c.seq > since) {
        if changes.len() == limit {
            break;
        }
        next = change.seq;
        if cg.change_visible(change, viewer) {
            changes.push(json!({ "seq": change.seq, "id": change.id, "what": change.what }));
        }
    }
    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "changes": changes, "next": next, "truncated": truncated }),
    )
}

#[derive(Debug, Deserialize)]
struct CoreGraphDirectQuery {
    id: String,
    viewer: Option<String>,
}

fn can_read_cg_object(obj: &CoreGraphObject, viewer: &str) -> bool {
    let server_deny = Value::String("deny".to_owned());
    evaluate_read_authority(
        &obj.owner,
        obj.object_policy.as_ref(),
        None,
        Some(&server_deny),
        viewer,
    )
    .allowed
}

fn can_write_cg_object(obj: &CoreGraphObject, actor: &str) -> bool {
    if obj.owner == actor || obj.managers.iter().any(|m| m == actor) {
        return true;
    }
    let server_deny = Value::String("deny".to_owned());
    matches!(
        evaluate_effective_role(
            &obj.owner,
            obj.object_policy.as_ref(),
            None,
            Some(&server_deny),
            actor,
        ),
        Some(NoteRole::Write | NoteRole::Admin)
    )
}

async fn api_core_graph_direct(
    State(state): State<AppState>,
    Query(query): Query<CoreGraphDirectQuery>,
) -> Response {
    // A7: `grant_id` is ALWAYS ignored outside embed slots.
    let viewer = query.viewer.as_deref().unwrap_or("outsider");
    let kn = &state.default_home.routes_state().knowledge;
    let cg = kn.core_graph.read().unwrap_or_else(PoisonError::into_inner);
    let Some(obj) = cg.objects.get(&query.id) else {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "status": "unavailable" }),
        );
    };
    if !can_read_cg_object(obj, viewer) {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "status": "unavailable" }),
        );
    }
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "status": "shown",
            "object": {
                "id": obj.id,
                "title": obj.title,
                "body": obj.body,
                "uri": format!("id://{}", obj.id),
            },
        }),
    )
}

/// The members of `col` that `viewer` may read, as id, title and body.
fn readable_cg_members(cg: &CoreGraphState, col: &CoreGraphCollection, viewer: &str) -> Vec<Value> {
    col.members
        .iter()
        .filter_map(|mid| cg.objects.get(mid))
        .filter(|mobj| can_read_cg_object(mobj, viewer))
        .map(|mobj| json!({ "id": mobj.id, "title": mobj.title, "body": mobj.body }))
        .collect()
}

/// One object, composed live for one viewer: its own words, then each of
/// its inner embeds one level deep. An embed shows only what the viewer may
/// read with their own rights; anything else is a bare unavailable slot that
/// says nothing about the target (A1, A8, A10). A snapshot embed shows the
/// target's pinned snapshot, a live embed its current body, and an embedded
/// collection its members the viewer may read.
fn compose_cg_object(cg: &CoreGraphState, obj: &CoreGraphObject, viewer: &str) -> Value {
    let embeds: Vec<Value> = obj
        .inner_embeds
        .iter()
        .map(|inner| match cg.objects.get(&inner.target_id) {
            Some(target) if can_read_cg_object(target, viewer) => {
                let snapshot = inner.kind == "snapshot";
                json!({
                    "link_id": inner.link_id,
                    "status": "shown",
                    "kind": if snapshot { "snapshot" } else { "live" },
                    "id": target.id,
                    "title": target.title,
                    "body": if snapshot { &target.pinned_snapshot_body } else { &target.body },
                })
            }
            None => match cg.collections.get(&inner.target_id) {
                // A collection is always visible as a container; its slot
                // draws in, live, only the members this viewer may read.
                Some(col) => json!({
                    "link_id": inner.link_id,
                    "status": "shown",
                    "kind": "live",
                    "id": col.id,
                    "collection": true,
                    "members": readable_cg_members(cg, col, viewer),
                }),
                None => json!({ "link_id": inner.link_id, "status": "unavailable" }),
            },
            Some(_) => json!({ "link_id": inner.link_id, "status": "unavailable" }),
        })
        .collect();
    json!({
        "ok": true,
        "kind": "object",
        "id": obj.id,
        "title": obj.title,
        "body": obj.body,
        "version": obj.version,
        "embeds": embeds,
    })
}

/// The composed view behind the graph page (#14037): an object with its
/// embeds drawn in, or a collection with the members the viewer may read.
/// A missing or unreadable object answers exactly as a missing one does.
async fn api_core_graph_compose(
    State(state): State<AppState>,
    Query(query): Query<CoreGraphDirectQuery>,
) -> Response {
    let viewer = query.viewer.as_deref().unwrap_or("outsider");
    let kn = &state.default_home.routes_state().knowledge;
    let cg = kn.core_graph.read().unwrap_or_else(PoisonError::into_inner);
    if let Some(obj) = cg.objects.get(&query.id) {
        if can_read_cg_object(obj, viewer) {
            return json_nosniff(StatusCode::OK, compose_cg_object(&cg, obj, viewer));
        }
    } else if let Some(col) = cg.collections.get(&query.id) {
        let members = readable_cg_members(&cg, col, viewer);
        return json_nosniff(
            StatusCode::OK,
            json!({ "ok": true, "kind": "collection", "id": col.id, "members": members }),
        );
    }
    json_nosniff(
        StatusCode::FORBIDDEN,
        json!({ "ok": false, "status": "unavailable" }),
    )
}

#[derive(Debug, Deserialize)]
struct TranscludeEmbedReq {
    link_id: String,
    target_id: String,
    target_kind: Option<String>,
    kind: Option<String>,
    pinned_body: Option<String>,
    members_digest: Option<String>,
    pinned_members: Option<Vec<String>>,
    grant: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct TranscludeReq {
    viewer: Option<String>,
    source_id: Option<String>,
    #[serde(default)]
    delegated_views_enabled: bool,
    now: Option<i64>,
    embeds: Option<Vec<TranscludeEmbedReq>>,
}

fn validate_object_grant(
    grant: &Value,
    embed: &TranscludeEmbedReq,
    target: &CoreGraphObject,
    now: i64,
) -> Option<String> {
    if embed.kind.as_deref() != Some("snapshot") {
        return None; // A3: live embeds always refuse view grants
    }
    let grant_id = grant.get("grant_id").and_then(Value::as_str)?;
    let issuer = grant.get("issuer").and_then(Value::as_str)?;
    let managers: Vec<&str> = if target.managers.is_empty() {
        vec![target.owner.as_str()]
    } else {
        target.managers.iter().map(String::as_str).collect()
    };
    if !managers.contains(&issuer) {
        return None; // A2: issuer must be target area manager
    }
    let link = grant.get("link").and_then(Value::as_str)?;
    if link != embed.link_id {
        return None; // A5: bound strictly to single embed link
    }
    let covers = grant.get("covers").and_then(Value::as_object)?;
    if covers.len() != 1 || covers.get("object").and_then(Value::as_str) != Some(target.id.as_str())
    {
        return None; // A4: covers exact object pin only
    }
    let not_before = grant.get("not_before").and_then(Value::as_i64)?;
    let not_after = grant.get("not_after").and_then(Value::as_i64)?;
    let window = not_after.checked_sub(not_before)?;
    if window <= 0 || window > MAX_DELEGATED_GRANT_SECS || now < not_before || now > not_after {
        return None; // A6: window <= 7 days and currently active
    }
    Some(grant_id.to_owned())
}

fn validate_collection_grant(
    grant: &Value,
    embed: &TranscludeEmbedReq,
    col: &CoreGraphCollection,
    objects: &HashMap<String, CoreGraphObject>,
    now: i64,
) -> Option<String> {
    if embed.kind.as_deref() != Some("snapshot") {
        return None;
    }
    let grant_id = grant.get("grant_id").and_then(Value::as_str)?;
    let issuer = grant.get("issuer").and_then(Value::as_str)?;
    let managers: Vec<&str> = if col.managers.is_empty() {
        vec![col.owner.as_str()]
    } else {
        col.managers.iter().map(String::as_str).collect()
    };
    if !managers.contains(&issuer) {
        return None;
    }
    let link = grant.get("link").and_then(Value::as_str)?;
    if link != embed.link_id {
        return None;
    }
    let covers = grant.get("covers").and_then(Value::as_object)?;
    let expected_digest = embed.members_digest.as_deref()?;
    if covers.len() != 2
        || covers.get("root").and_then(Value::as_str) != Some(col.id.as_str())
        || covers.get("members_digest").and_then(Value::as_str) != Some(expected_digest)
    {
        return None;
    }
    let pinned = embed.pinned_members.as_deref()?;
    if pinned.is_empty() || pinned.iter().any(|m| m.contains(',')) {
        return None;
    }
    let computed_digest = sha256_hex(pinned.join(",").as_bytes());
    if computed_digest != expected_digest {
        return None;
    }
    for mid in pinned {
        if !col.members.iter().any(|m| m == mid) {
            return None;
        }
        let mobj = objects.get(mid)?;
        if !can_read_cg_object(mobj, issuer) && !mobj.managers.iter().any(|m| m == issuer) {
            return None;
        }
    }
    let not_before = grant.get("not_before").and_then(Value::as_i64)?;
    let not_after = grant.get("not_after").and_then(Value::as_i64)?;
    let window = not_after.checked_sub(not_before)?;
    if window <= 0 || window > MAX_DELEGATED_GRANT_SECS || now < not_before || now > not_after {
        return None;
    }
    Some(grant_id.to_owned())
}

async fn api_core_graph_transclude(
    State(state): State<AppState>,
    Json(req): Json<TranscludeReq>,
) -> Response {
    let viewer = req.viewer.as_deref().unwrap_or("outsider");
    let Some(source_id) = req
        .source_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "source_unreadable" }),
        );
    };
    let now = req.now.unwrap_or(1_700_000_000);
    let kn = &state.default_home.routes_state().knowledge;
    let cg = kn.core_graph.read().unwrap_or_else(PoisonError::into_inner);

    let Some(source) = cg.objects.get(source_id) else {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "source_unreadable" }),
        );
    };
    if !can_read_cg_object(source, viewer) {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "source_unreadable" }),
        );
    }

    let mut slots = Vec::new();
    for embed in req.embeds.unwrap_or_default() {
        let is_collection = embed.target_kind.as_deref() == Some("collection")
            || cg.collections.contains_key(&embed.target_id);

        if is_collection {
            let Some(col) = cg.collections.get(&embed.target_id) else {
                slots.push(json!({ "link_id": embed.link_id, "status": "unavailable" }));
                continue;
            };
            let _ = &col.area;
            let granted_id = if req.delegated_views_enabled {
                embed
                    .grant
                    .as_ref()
                    .and_then(|g| validate_collection_grant(g, &embed, col, &cg.objects, now))
            } else {
                None
            };
            let candidate_ids: Vec<&str> = if granted_id.is_some() {
                // A9: ONLY verified pinned_members; NEVER fall back to live `col.members`!
                embed
                    .pinned_members
                    .as_deref()
                    .map(|pm| pm.iter().map(String::as_str).collect())
                    .unwrap_or_default()
            } else {
                col.members.iter().map(String::as_str).collect()
            };
            let mut visible_members = Vec::new();
            for mid in candidate_ids {
                if let Some(mobj) = cg.objects.get(mid)
                    && (granted_id.is_some() || can_read_cg_object(mobj, viewer))
                {
                    visible_members.push(json!({
                        "id": mobj.id,
                        "title": mobj.title,
                        "body": mobj.body,
                    }));
                }
            }
            let mut slot = json!({
                "link_id": embed.link_id,
                "status": "shown",
                "members": visible_members,
            });
            if let Some(gid) = granted_id
                && let Some(obj) = slot.as_object_mut()
            {
                obj.insert("via".to_owned(), Value::String(gid));
            }
            slots.push(slot);
            continue;
        }

        let Some(target) = cg.objects.get(&embed.target_id) else {
            slots.push(json!({ "link_id": embed.link_id, "status": "unavailable" }));
            continue;
        };
        let _ = &target.area;
        let directly_readable = can_read_cg_object(target, viewer);
        let granted_id = if !directly_readable && req.delegated_views_enabled {
            embed
                .grant
                .as_ref()
                .and_then(|g| validate_object_grant(g, &embed, target, now))
        } else {
            None
        };

        if !directly_readable && granted_id.is_none() {
            // A1 / A10: strictly minimal unavailable payload (zero title/body/area/count leak)
            slots.push(json!({ "link_id": embed.link_id, "status": "unavailable" }));
            continue;
        }

        let rendered_body = if embed.kind.as_deref() == Some("snapshot") {
            embed
                .pinned_body
                .clone()
                .unwrap_or_else(|| target.body.clone())
        } else {
            target.body.clone()
        };

        // A8: inner embeds inside a granted outer doc are checked strictly by viewer's OWN rights!
        let inner_slots: Vec<Value> = target
            .inner_embeds
            .iter()
            .map(|inner| {
                let _ = &inner.kind;
                if let Some(inner_obj) = cg.objects.get(&inner.target_id)
                    && can_read_cg_object(inner_obj, viewer)
                {
                    json!({
                        "link_id": inner.link_id,
                        "status": "shown",
                        "title": inner_obj.title,
                        "body": inner_obj.body,
                    })
                } else {
                    json!({
                        "link_id": inner.link_id,
                        "status": "unavailable",
                    })
                }
            })
            .collect();

        let mut slot = json!({
            "link_id": embed.link_id,
            "status": "shown",
            "title": target.title,
            "body": rendered_body,
        });
        if !inner_slots.is_empty()
            && let Some(obj) = slot.as_object_mut()
        {
            obj.insert("inner_slots".to_owned(), Value::Array(inner_slots));
        }
        if let Some(gid) = granted_id
            && let Some(obj) = slot.as_object_mut()
        {
            obj.insert("via".to_owned(), Value::String(gid));
        }
        slots.push(slot);
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "source": {
                "id": source.id,
                "uri": format!("id://{}", source.id),
            },
            "slots": slots,
        }),
    )
}
