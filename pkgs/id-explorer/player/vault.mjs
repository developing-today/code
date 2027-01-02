import {maxBytes} from "./saves.mjs";
import {attachAutoHints} from "./auto-hints.mjs";
import {
  instantiate,
  pinSnapshot,
  editTemplate,
  digestStr,
  isDayRollover,
  createTranscludeBar,
  parseDirectives,
} from "./transclude.mjs";
import {attachLinkPreviews} from "./link-preview.mjs";
import {readLocalCachedGraph} from "./graph-client.mjs";
import {parseSubjectRef} from "./graph-explorer.mjs";

const CROSS_APP_PREFIXES = Object.freeze({
  issue: { app: "issue-board", url: (id, ref) => `/try/player/?app=issue-board&ref=${encodeURIComponent(ref)}` },
  page: { app: "workspace-pages", url: (id, ref) => `/try/player/?app=workspace-pages&ref=${encodeURIComponent(ref)}` },
  bookmark: { app: "bookmarks", url: (id, ref) => `/try/player/?app=bookmarks&ref=${encodeURIComponent(ref)}` },
  thread: { app: "forums", url: (id, ref) => `/try/player/?app=forums&ref=${encodeURIComponent(ref)}` },
  post: { app: "microblog", url: (id, ref) => `/try/player/?app=microblog&ref=${encodeURIComponent(ref)}` },
  "atlas-note": { app: "atlas-notes", url: (id) => `/try/services/atlas-notes/?note=${encodeURIComponent(id)}` },
  meeting: { app: "meeting-planner", url: (id) => `/try/services/meeting-planner/?date=${encodeURIComponent(id.slice(0, 10))}` },
  item: { app: "checklist", url: (id, ref) => `/try/player/?app=checklist&ref=${encodeURIComponent(ref)}` },
  cell: { app: "notebook", url: (id, ref) => `/try/player/?app=notebook&ref=${encodeURIComponent(ref)}` },
  quote: { app: "qotd", url: (id, ref) => `/try/player/?app=qotd&ref=${encodeURIComponent(ref)}` },
});

export function resolveCrossAppTarget(rawTarget) {
  const s = String(rawTarget || "").trim();
  if (!s || !s.includes(":")) return null;
  const parsed = parseSubjectRef(s);
  const entry = CROSS_APP_PREFIXES[parsed.kind];
  if (!entry) return null;
  return {
    app: entry.app,
    kind: parsed.kind,
    id: parsed.id,
    ref: parsed.ref,
    href: entry.url(parsed.id, parsed.ref),
  };
}

const transcludeSnapKey = (scope) => `id.vault.transclude.v1:${encodeURIComponent(scope || "local")}`;

function loadPersistedSnapshots(scope) {
  const map = new Map();
  try {
    const raw = typeof localStorage !== "undefined" ? localStorage.getItem(transcludeSnapKey(scope)) : null;
    if (!raw) return map;
    const parsed = JSON.parse(raw);
    if (parsed && typeof parsed === "object") {
      for (const [k, v] of Object.entries(parsed)) {
        if (v && typeof v === "object" && v.manifest && typeof v.sourceBody === "string") {
          map.set(k, v);
        }
      }
    }
  } catch {}
  return map;
}

function savePersistedSnapshots(scope, map) {
  try {
    if (typeof localStorage === "undefined" || !(map instanceof Map)) return;
    const obj = {};
    for (const [k, v] of map.entries()) {
      if (typeof k === "string" && v && typeof v === "object") obj[k] = v;
    }
    localStorage.setItem(transcludeSnapKey(scope), JSON.stringify(obj));
  } catch {}
}

function resolveVaultDirectives(content, notes, todayIso) {
  const parsed = parseDirectives(String(content || ""));
  if (!parsed.ok || !parsed.directives.length) return [];
  const cached = (() => {
    try {
      return typeof localStorage !== "undefined" ? readLocalCachedGraph(localStorage) : { nodes: [] };
    } catch {
      return { nodes: [] };
    }
  })();
  const resolved = [];
  for (const d of parsed.directives) {
    if (d.kind === "Wikilink") continue;
    const target = d.target;
    const bare = target.includes(":") ? target.slice(target.indexOf(":") + 1) : target;
    let body = null;
    const localNote = notes?.get(target) || notes?.get(bare);
    if (localNote && typeof localNote.content === "string") {
      body = localNote.content;
    } else if (target === "quote:today" || target === "qotd:today" || target === "qotd") {
      body = `Quote of the day (${todayIso})`;
    } else {
      const hit = (cached.nodes || []).find((n) => n.ref === target || n.id === target || n.label === bare);
      if (hit) body = String(hit.label || hit.ref || target);
    }
    if (body != null) {
      resolved.push({
        ref: target,
        targetSha: digestStr(body),
        args: d.args || [],
        content: body,
      });
    }
  }
  return resolved;
}

// Roc owns Markdown, YAML preservation and the link graph. OBS1 carries
// exact bodies, which the lighter records intentionally leave out.
const sessions = new WeakMap();

// Each unfinished note has its own key. A recovered draft may be open in
// another tab, so a changed key forks a new draft instead of overwriting it.
// Drafts never enter the guest, public graph or portable file until saved.
const draftPrefix = scope=>"id.vault-draft/v1/"+encodeURIComponent(scope)+"/";
export function draftShelf(scope="local",storage) {
  return browserDrafts(draftPrefix(scope),storage);
}

// Shared by Vault and Checklist. The caller owns the storage namespace
// and the interpretation of name, content and the original version.
export function browserDrafts(prefix,storage=()=>localStorage) {
  function keys(db) {
    const found = [];
    for (let i=0; i<db.length; i++) {
      const key = db.key(i);
      if (key?.startsWith(prefix)) found.push(key);
    }
    return found;
  }
  function load() {
    const drafts = [];
    let warning = "";
    try {
      const db = storage();
      for (const id of keys(db)) {
        const raw = db.getItem(id);
        if (raw==null) continue;
        try {
          const {name,content,base,time} = JSON.parse(raw);
          if (typeof name!=="string" || typeof content!=="string" ||
              !Number.isSafeInteger(time) || time<0 ||
              !(base===null || (typeof base?.name==="string" && typeof base.content==="string"))) {
            throw new Error("Invalid draft");
          }
          drafts.push({id,raw,name,content,base,time,kept:true,recovered:true});
        } catch { warning = "A damaged draft could not be opened. Its original copy is still here."; }
      }
    } catch { warning = "Browser storage is unavailable. Export your work before closing."; }
    return {drafts:drafts.sort((a,b)=>b.time-a.time),warning};
  }
  function write(draft) {
    draft.kept = false;
    draft.recovered = false;
    try {
      const db = storage();
      const same = draft.id && db.getItem(draft.id)===draft.raw;
      const id = same ? draft.id : prefix+crypto.randomUUID();
      const {name,content,base} = draft;
      const raw = JSON.stringify({name,content,base,time:Date.now()});
      db.setItem(id,raw);
      draft.id = id;
      draft.raw = raw;
      draft.kept = true;
    } catch { /* Keep the live text and the last good recovery copy. */ }
    return draft.kept;
  }
  function remove(draft) {
    if (!draft?.id) return true;
    try {
      const db = storage();
      if (db.getItem(draft.id)===draft.raw) db.removeItem(draft.id);
      return true;
    } catch { return false; }
  }
  function clear() {
    try {
      const db = storage();
      for (const key of keys(db)) db.removeItem(key);
      return true;
    } catch { return false; }
  }
  return {load,write,remove,clear};
}

// Reattach an edit only if its full original body still matches. An import
// or concurrent edit can leave an identically named but different note.
// Such drafts stay separate, as do multiple revisions of the same note.
export function bindDrafts(entries,notes) {
  const drafts = new Map();
  for (const draft of entries) {
    const base = draft.base;
    const attach = base && notes.get(base.name)?.content===base.content && !drafts.has(base.name);
    drafts.set(attach ? base.name : Symbol(),draft);
  }
  return drafts;
}

export function forgetVaultDrafts(scope="local") {
  return draftShelf(scope).clear();
}

// Called by the host only after the updated guest is durable. Until then a
// quota failure or an interrupted write must leave the recovery text intact.
export function confirmVaultSave(app) {
  const s = sessions.get(app);
  if (!s?.waiting.size) return;
  for (const draft of s.waiting) {
    if (s.shelf.remove(draft)) s.waiting.delete(draft);
  }
}

export function indexVault(records,snapshot) {
  if (snapshot?.v !== "OBS1" || !Array.isArray(snapshot.notes) || !Array.isArray(records?.notes)) return null;
  const bodies = new Map(snapshot.notes.map(n=>[n.name,n.content]));
  const notes = new Map();
  const incoming = new Map();
  for (const note of records.notes) {
    const content = bodies.get(note.name);
    if (typeof content !== "string" || !Array.isArray(note.links)) return null;
    notes.set(note.name,{...note,content});
  }
  for (const {from,to} of records.backlink_edges) {
    if (!notes.has(from)) continue;
    if (!incoming.has(to)) incoming.set(to,new Set());
    incoming.get(to).add(from);
  }
  return {notes,incoming};
}

export function matchesNote(note,query) {
  const term = query.trim().normalize().toLowerCase();
  return [note.name,note.content].some(s=>s.normalize().toLowerCase().includes(term));
}

// Detect an unclosed `[[<query>` immediately before the cursor on the same line.
export function findWikilinkQuery(text, cursor) {
  if (typeof text !== "string" || !Number.isInteger(cursor) || cursor < 0) return null;
  const pos = Math.min(cursor, text.length);
  const before = text.slice(0, pos);
  const open = before.lastIndexOf("[[");
  if (open < 0) return null;
  const afterOpen = before.slice(open + 2);
  if (afterOpen.includes("]]") || afterOpen.includes("\n") || afterOpen.includes("\r")) return null;
  const trailing = text.slice(pos, pos + 2) === "]]" ? 2 : 0;
  return { start: open, end: pos + trailing, query: afterOpen };
}

export function rankLocalWikilinkMatches(notes, drafts, query, limit = 8) {
  const term = String(query ?? "").trim().normalize().toLowerCase();
  const seen = new Set();
  const names = [];
  const add = name => {
    const clean = typeof name === "string" ? name.trim() : "";
    if (!clean || seen.has(clean)) return;
    seen.add(clean);
    names.push(clean);
  };
  if (drafts) for (const d of drafts.values()) add(d?.name);
  if (notes) for (const name of notes.keys()) add(name);
  const scored = [];
  for (const name of names) {
    const lower = name.normalize().toLowerCase();
    let score = -1;
    if (!term) score = 0;
    else if (lower === term) score = 100;
    else if (lower.startsWith(term)) score = 60;
    else if (lower.includes(term)) score = 30;
    if (score >= 0) scored.push({ name, score });
  }
  scored.sort((a, b) => b.score - a.score || a.name.localeCompare(b.name));
  return scored.slice(0, limit).map(({ name }) => ({
    id: name,
    label: name,
    kind: "note",
    insert: name,
    source: "local",
  }));
}

export function filterGraphWikilinkResults(items, limit = 8) {
  if (!Array.isArray(items)) return [];
  const results = [];
  const seen = new Set();
  for (const item of items) {
    if (!item || typeof item.id !== "string" || !item.id || seen.has(item.id)) continue;
    const obj = item.object && typeof item.object === "object" ? item.object : {};
    const kind = String(obj.kind ?? item.kind ?? "");
    // Strictly keep graph objects and exclude submitted external code/docs.
    if (["external_code", "external_doc", "code", "source", "submission"].includes(kind.toLowerCase())) continue;
    if (item.room === "code" || item.external === true) continue;
    const label = String(obj.label || obj.title || obj.key || item.text || item.id).replace(/\s+/g, " ").trim().slice(0, 64);
    seen.add(item.id);
    results.push({
      id: item.id,
      label: label || item.id,
      kind: kind || "graph",
      insert: item.id,
      source: "graph",
    });
    if (results.length >= limit) break;
  }
  return results;
}

export function applyWikilinkCompletion(text, match, target) {
  const safeText = typeof text === "string" ? text : "";
  const insertion = "[[" + String(target ?? "") + "]]";
  const value = safeText.slice(0, match.start) + insertion + safeText.slice(match.end);
  return { value, cursor: match.start + insertion.length };
}

export function markdownFileName(name) {
  const clean = name.replace(/[\u0000-\u001f\\/:*?"<>|\u202a-\u202e\u2066-\u2069]/gu,"-")
    .replace(/\.md$/i,"").replace(/^[. ]+|[. ]+$/g,"");
  return (Array.from(clean).slice(0,60).join("") || "Untitled")+".md";
}

export async function readMarkdown(file) {
  if (file.size>maxBytes) throw new Error("This note exceeds the portable save limit.");
  let content;
  try {
    const bytes = await file.arrayBuffer();
    content = new TextDecoder("utf-8",{fatal:true,ignoreBOM:true}).decode(bytes);
    if (content.includes("\0")) throw new Error();
  } catch {
    throw new Error("Choose a UTF-8 Markdown or text file.");
  }
  const name = file.name.replace(/\.(?:md|markdown|txt)$/i,"").trim() || "Untitled";
  return {name,content};
}

function download(note) {
  const link = document.createElement("a");
  link.download = markdownFileName(note.name);
  link.href = URL.createObjectURL(new Blob([note.content],{type:"text/markdown;charset=utf-8"}));
  link.click();
  setTimeout(()=>URL.revokeObjectURL(link.href),30000);
}

function element(tag,cls,text) {
  const el = document.createElement(tag);
  if (cls) el.className = cls;
  if (text!=null) el.textContent = text;
  return el;
}
function button(label,click,id) {
  const el = element("button","",label);
  el.type = click ? "button" : "submit";
  if (id) el.id = id;
  el.onclick = click || null;
  return el;
}
function field(tag,label,value) {
  const el = element(tag);
  el.setAttribute("aria-label",label);
  el.placeholder = label;
  el.value = value;
  el.autocomplete = "off";
  return el;
}

// Incoming and outgoing counts are always for the saved version. A link to
// a missing note can start a local draft without silently creating a record.
function connections(name,index,open) {
  const links = index.notes.get(name)?.links ?? [];
  const sources = [...(index.incoming.get(name) ?? [])];
  const section = element("section","vault-network");
  section.setAttribute("aria-label","Saved note connections");
  const groups = element("div","vault-groups");
  for (const [label,type,targets] of [["Backlinks","backlink",sources],["Links to","link",links]]) {
    const stack = element("div");
    stack.append(element("h3","",label+" · "+targets.length));
    if (!targets.length) stack.append(element("small","","None yet"));
    for (const target of targets) {
      const cross = resolveCrossAppTarget(target);
      const b = button(target,()=>open(target));
      b.dataset[type] = target;
      b.dataset.linkRef = target;
      if (cross) {
        b.append(element("small","",` ↗ ${cross.app}`));
        b.className = "cross-app-link";
      } else if (!index.notes.has(target)) {
        b.append(element("small",""," + New"));
        b.className = "unwritten";
      }
      stack.append(b);
    }
    groups.append(stack);
  }
  section.append(groups);
  return section;
}

export function renderVault(surface,app,input,preserve=false,scope="local",options={}) {
  let session = sessions.get(app);
  if (preserve && session?.scope===scope && session.root?.parentNode===surface) return true;
  const records = app.records();
  const index = indexVault(records,JSON.parse(app.snapshot()));
  if (!index) return false;
  const {notes} = index;
  if (session?.scope!==scope) {
    const shelf = draftShelf(scope);
    const recovery = shelf.load();
    const drafts = bindDrafts(recovery.drafts,notes);
    let key = records.active_note;
    // Loading an explicit file should open its chosen note, while a
    // reload should resume whichever draft this tab was editing.
    if (!surface.querySelector(".vault-shell")) {
      let focus;
      try { focus = sessionStorage.getItem(draftPrefix(scope)); } catch {}
      const saved = [...drafts].find(([,d])=>d.id===focus);
      if (saved) key = saved[0];
      else if (focus!=="saved" && drafts.size) key = drafts.keys().next().value;
    }
    session = {scope,shelf,drafts,key,waiting:new Set(),events:records.events,query:"",warning:recovery.warning};
    sessions.set(app,session);
  }
  const s = session;
  function remember() {
    try { sessionStorage.setItem(draftPrefix(scope),s.drafts.get(s.key)?.id || "saved"); } catch {}
  }
  if (s.pending) {
    const {key,name,content} = s.pending;
    const active = notes.get(records.active_note);
    if (active && (!name || name===active.name) && active.content===content) {
      const saved = s.drafts.get(key);
      if (saved?.id) s.waiting.add(saved);
      s.drafts.delete(key);
      s.query = "";
      s.notice = "";
      s.key = active.name;
      remember();
    } else {
      s.notice = "The note could not be saved. Keep the draft or export it.";
    }
    s.pending = null;
  } else if (s.events !== records.events) {
    s.key = records.active_note;
    s.notice = "";
    remember();
  }
  s.events = records.events;
  if (!notes.has(s.key) && !s.drafts.has(s.key)) s.key = Symbol();

  function show(key) {
    if (key === s.key) return;
    s.key = key;
    s.notice = "";
    s.query = "";
    remember();
    if (notes.has(key)) input(JSON.stringify({kind:"Select",name:key}));
    else renderVault(surface,app,input,false,scope);
    const field = surface.querySelector(notes.has(key) || s.drafts.get(key)?.name
      ? '[name="content"]' : '[name="name"]');
    field?.focus();
  }
  function create(name,content="") {
    const key = Symbol();
    if (name || content) {
      const draft = {name,content,base:null};
      s.drafts.set(key,draft);
      s.shelf.write(draft);
    }
    show(key);
  }
  function follow(name) {
    const cross = resolveCrossAppTarget(name);
    if (cross) {
      if (typeof options.onNavigateCrossApp === "function") {
        options.onNavigateCrossApp(cross);
      } else if (typeof location !== "undefined") {
        location.href = cross.href;
      }
      return;
    }
    if (notes.has(name)) return show(name);
    for (const [key,draft] of s.drafts) {
      if (typeof key==="symbol" && draft.name===name) return show(key);
    }
    create(name);
  }

  const key = s.key;
  const stored = notes.get(key);
  const base = stored ? {name:stored.name,content:stored.content} : null;
  const draft = s.drafts.get(key) ?? {name:stored?.name ?? "",content:stored?.content ?? "",base};
  const root = element("div","vault-shell");
  s.root = root;
  const side = element("section","vault-library");
  const top = element("div","vault-head");
  const file = element("input");
  file.type = "file";
  file.id = "vault-import";
  file.accept = ".md,.markdown,.txt";
  file.hidden = true;
  const choose = button("Import",()=>file.click());
  choose.title = "Import Markdown or plain text as a draft";
  const warning = element("small","vault-warning",s.warning);
  warning.setAttribute("role","status");
  file.onchange = async()=>{
    const selected = file.files?.[0];
    if (!selected) return;
    choose.disabled = true;
    try {
      const {name,content} = await readMarkdown(selected);
      if (root.isConnected) create(name,content);
    } catch (error) {
      warning.textContent = error.message;
    } finally {
      file.value = "";
      choose.disabled = false;
    }
  };
  top.append(element("h2","","Notes · "+notes.size),choose,file,button("New note",()=>create(""),"vault-new"));
  const search = field("input","Search titles and text",s.query);
  search.type = "search";
  search.id = "vault-search";
  const library = element("nav","vault-list");
  library.setAttribute("aria-label","Open note");
  side.append(top,warning,search,library);

  function labelItem(item,id,n) {
    const label = element("span","vault-title",n.name || "Untitled");
    const snippet = n.content.slice(0,140).replace(/\s+/g," ").trim();
    if (snippet) label.append(element("small","",snippet));
    item.replaceChildren(label);
    if (s.drafts.has(id)) item.append(element("small","vault-badge","Draft"));
  }
  let current;
  function browse() {
    current = null;
    const list = document.createDocumentFragment();
    function append(id,n) {
      if (!matchesNote(n,s.query)) return;
      const item = button("",()=>show(id));
      if (typeof id==="string") item.dataset.note = id;
      else item.dataset.draft = "";
      if (id===key) {
        current = item;
        item.setAttribute("aria-current","page");
      }
      labelItem(item,id,n);
      list.append(item);
    }
    for (const [id,n] of s.drafts) if (typeof id==="symbol") append(id,n);
    for (const [id,n] of notes) append(id,s.drafts.get(id) ?? n);
    if (s.query && !list.childElementCount) list.append(element("small","","No matching notes"));
    library.replaceChildren(list);
  }
  search.oninput = ()=>{s.query=search.value;browse();};
  browse();

  const pane = element("section","vault-pane");
  const form = element("form","vault-editor");
  form.dataset.formId = "save_note";
  const title = field("input","Note name",draft.name);
  title.name = "name";
  const body = field("textarea","Write Markdown. Type [[Note name]] to make a link.",draft.content);
  body.name = "content";
  body.rows = 9;
  body.setAttribute("aria-label","Markdown");
  const save = button("Save note");
  save.className = "primary";
  const tools = element("div","vault-tools");
  const status = element("small","vault-status");
  status.setAttribute("role","status");
  const discard = button("Discard draft",()=>{
    if (!confirm("Discard these unsaved edits? Your saved notes will stay intact.")) return;
    if (!s.shelf.remove(draft)) {
      status.textContent = "Could not remove this draft from the browser.";
      return;
    }
    s.drafts.delete(key);
    s.key = stored?.name ?? records.active_note;
    s.notice = "";
    remember();
    renderVault(surface,app,input,false,scope);
  },"vault-discard");
  function describe() {
    const hasDraft = s.drafts.has(key);
    const detached = !stored && draft.base;
    save.textContent = detached || (stored && draft.name!==stored.name) ? "Save as copy" : "Save note";
    save.disabled = !stored && !draft.name.trim() && !draft.content;
    discard.hidden = !hasDraft;
    let message = "";
    if (hasDraft && !draft.kept) message = "Draft only in this tab. Export it before closing.";
    else if (detached) message = "Separate draft. The original changed or has another edit. Give this copy its own title.";
    else if (hasDraft) message = draft.recovered ? "Recovered draft from this browser." : "Draft saved in this browser.";
    else if (stored) message = "Saved note";
    else message = "Use [[note names]] to link your notes.";
    status.classList.toggle("vault-warning",Boolean(detached || s.notice || (hasDraft && !draft.kept)));
    if (status.textContent!==(s.notice || message)) status.textContent = s.notice || message;
  }
  function changed() {
    s.notice = "";
    const unchanged = stored ? draft.name===stored.name && draft.content===stored.content :
      !draft.name && !draft.content;
    if (unchanged && s.shelf.remove(draft)) {
      s.drafts.delete(key);
    } else {
      s.drafts.set(key,draft);
      s.shelf.write(draft);
    }
    remember();
    describe();
    if (current && !s.query && (stored || s.drafts.has(key))) labelItem(current,key,draft);
    else browse();
  }
  const todayIso = new Date().toISOString().slice(0, 10);
  const localNoteHints = () =>
    rankLocalWikilinkMatches(notes, s.drafts, "", 32).map((item) => ({
      ref: `note:${item.insert}`,
      label: item.label,
      source: "graph",
      detail: "vault",
    }));

  const searchHints = attachAutoHints(search, {
    fetchHints: localNoteHints,
    useGraphClient: true,
    onSelect: (chosen) => {
      s.query = chosen.label || chosen.ref;
      browse();
    },
  });
  const titleHints = attachAutoHints(title, {
    fetchHints: localNoteHints,
    useGraphClient: true,
    onSelect: () => {
      draft.name = title.value;
      changed();
    },
  });
  const bodyHints = attachAutoHints(body, {
    fetchHints: localNoteHints,
    useGraphClient: true,
    onSelect: () => {
      draft.content = body.value;
      changed();
      body.focus();
    },
  });

  if (!s.snapshots) s.snapshots = loadPersistedSnapshots(scope);
  const snapKey = typeof key === "string" ? key : "__draft__";
  const prevSnap = s.snapshots.get(snapKey);
  const resolvedRefs = resolveVaultDirectives(draft.content, notes, todayIso);
  const currentSnap = prevSnap
    ? prevSnap.mode === "Pinned"
      ? prevSnap
      : instantiate(draft.content, todayIso, "v1", resolvedRefs.length ? resolvedRefs : prevSnap.manifest.resolvedRefs)
    : instantiate(draft.content, todayIso, "v1", resolvedRefs);
  const dayRollover = Boolean(
    prevSnap && isDayRollover(prevSnap.manifest.date, todayIso),
  );
  s.snapshots.set(snapKey, currentSnap);
  savePersistedSnapshots(scope, s.snapshots);

  const transcludeMount = element("div", "vault-transclude-mount");
  function renderTranscludeBar() {
    const snap = s.snapshots.get(snapKey) || currentSnap;
    const bar = createTranscludeBar({
      doc: document,
      mode: snap.mode,
      instantiationSha: snap.manifest.instantiationSha || digestStr(draft.content),
      dayRollover,
      date: snap.manifest.date || todayIso,
      onModeChange: (nextMode) => {
        const cur = s.snapshots.get(snapKey) || snap;
        const freshRefs = resolveVaultDirectives(draft.content, notes, todayIso);
        const updated =
          nextMode === "Pinned"
            ? pinSnapshot(instantiate(draft.content, cur.manifest.date || todayIso, cur.manifest.version || "v1", freshRefs.length ? freshRefs : cur.manifest.resolvedRefs))
            : editTemplate(cur, draft.content);
        s.snapshots.set(snapKey, updated);
        savePersistedSnapshots(scope, s.snapshots);
        if (nextMode === "Pinned" && updated.sourceBody !== draft.content) {
          draft.content = updated.sourceBody;
          body.value = updated.sourceBody;
          changed();
        }
        renderTranscludeBar();
      },
    });
    if (bar) transcludeMount.replaceChildren(bar);
  }
  renderTranscludeBar();

  const bodyLinkStrip = element("div", "vault-body-links");
  function syncBodyLinkChips() {
    bodyLinkStrip.replaceChildren();
    const text = String(draft.content || "");
    const re = /\[\[([^\[\]\r\n]+)\]\]|@ref\(([^)\r\n]+)\)/g;
    let m;
    const seen = new Set();
    while ((m = re.exec(text)) !== null) {
      const raw = m[0];
      const wikiInner = m[1] ? m[1].trim() : "";
      const refInner = m[2] ? m[2].trim() : "";
      const inner = wikiInner || refInner;
      if (!inner || seen.has(raw)) continue;
      seen.add(raw);
      let target = wikiInner;
      if (!target && refInner) {
        const parsed = parseDirectives(raw);
        if (parsed?.ok && parsed.directives?.length > 0 && parsed.directives[0].target) {
          target = String(parsed.directives[0].target).trim();
        } else {
          const tm = /\btarget\s*=\s*(?:"([^"]*)"|'([^']*)'|([^,\s)]+))/.exec(refInner);
          target = (tm ? (tm[1] ?? tm[2] ?? tm[3] ?? "") : refInner).trim();
        }
      }
      if (!target) continue;
      const resolvedTarget = target;
      const chip = element("button", "id-ref-token", raw);
      chip.type = "button";
      chip.dataset.linkRef = raw;
      chip.onclick = () => {
        follow(resolvedTarget);
      };
      bodyLinkStrip.append(chip);
    }
    bodyLinkStrip.hidden = bodyLinkStrip.childElementCount === 0;
  }
  syncBodyLinkChips();

  const acBox = element("div", "vault-ac");
  acBox.setAttribute("role", "listbox");
  acBox.hidden = true;
  let acBlurTimer = null;
  function cancelAcBlur() {
    if (acBlurTimer != null) {
      clearTimeout(acBlurTimer);
      acBlurTimer = null;
    }
  }
  function hideAcBox() {
    cancelAcBlur();
    acBox.hidden = true;
    acBox.replaceChildren();
    body.setAttribute("aria-expanded", "false");
  }
  function syncAcBox() {
    cancelAcBlur();
    const match = findWikilinkQuery(body.value, body.selectionStart ?? body.value.length);
    if (!match) {
      hideAcBox();
      return;
    }
    const items = rankLocalWikilinkMatches(notes, s.drafts, match.query, 8);
    if (!items.length) {
      hideAcBox();
      return;
    }
    acBox.replaceChildren();
    for (const item of items) {
      const opt = button(item.label, () => {
        const applied = applyWikilinkCompletion(body.value, match, item.insert);
        body.value = applied.value;
        draft.content = applied.value;
        if (typeof body.setSelectionRange === "function") {
          body.setSelectionRange(applied.cursor, applied.cursor);
        }
        hideAcBox();
        syncBodyLinkChips();
        changed();
        body.focus();
      });
      opt.setAttribute("role", "option");
      acBox.append(opt);
    }
    acBox.hidden = false;
    body.setAttribute("aria-expanded", "true");
  }

  title.oninput = () => { draft.name = title.value; changed(); };
  body.onfocus = () => { cancelAcBlur(); };
  body.onblur = () => {
    cancelAcBlur();
    acBlurTimer = setTimeout(() => {
      acBlurTimer = null;
      hideAcBox();
    }, 140);
  };
  body.oninput = () => {
    draft.content = body.value;
    syncBodyLinkChips();
    syncAcBox();
    const cur = s.snapshots.get(snapKey);
    if (cur && cur.mode === "Template") {
      const freshRefs = resolveVaultDirectives(draft.content, notes, todayIso);
      s.snapshots.set(snapKey, instantiate(draft.content, todayIso, cur.manifest.version || "v1", freshRefs));
      savePersistedSnapshots(scope, s.snapshots);
      renderTranscludeBar();
    }
    changed();
  };
  body.setAttribute("role", "combobox");
  body.setAttribute("aria-autocomplete", "list");
  body.setAttribute("aria-expanded", "false");

  form.onsubmit = event=>{
    event.preventDefault();
    if (save.disabled) return;
    hideAcBox();
    bodyHints.hide();
    titleHints.hide();
    searchHints.hide();
    const name = draft.name.trim() ? draft.name : "";
    if (name!==key && notes.has(name)) {
      status.textContent = "That title is already saved. Choose a different name.";
      title.focus();
      return;
    }
    s.pending = {key,name,content:draft.content};
    input(JSON.stringify({kind:"save",name,content:draft.content,policy:"private"}));
  };
  body.onkeydown = event=>{
    if (event.key==="Enter" && (event.ctrlKey || event.metaKey) && !event.isComposing) {
      event.preventDefault();
      form.requestSubmit();
    }
  };
  describe();
  tools.append(save,button("Export .md",()=>download(draft),"vault-export"),discard);
  form.append(transcludeMount,title,body,acBox,bodyLinkStrip,tools,status);
  pane.append(form);
  if (stored && (stored.links.length || index.incoming.has(stored.name))) {
    pane.append(connections(stored.name,index,follow));
  }
  attachLinkPreviews(pane, {
    localRecords: {
      notes: Array.from(notes.values()).map((n) => ({
        id: n.name,
        name: n.name,
        title: n.name,
        content: n.content,
      })),
    },
    onOpen: (data) => {
      const rawRef = String(data?.ref || "");
      const cross = resolveCrossAppTarget(rawRef);
      if (cross) {
        follow(rawRef);
        return;
      }
      const target = rawRef.includes(":") ? rawRef.slice(rawRef.indexOf(":") + 1) : rawRef;
      follow(target);
    },
    onPin: () => {
      const cur = s.snapshots.get(snapKey) || currentSnap;
      const freshRefs = resolveVaultDirectives(draft.content, notes, todayIso);
      const pinned = pinSnapshot(instantiate(draft.content, cur.manifest.date || todayIso, cur.manifest.version || "v1", freshRefs.length ? freshRefs : cur.manifest.resolvedRefs));
      s.snapshots.set(snapKey, pinned);
      savePersistedSnapshots(scope, s.snapshots);
      renderTranscludeBar();
    },
    onInspectGraph: typeof options.onInspectGraph === "function" ? options.onInspectGraph : undefined,
  });
  root.append(side,pane);
  surface.replaceChildren(root);
  return true;
}
