import {maxBytes} from "./saves.mjs";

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
      const b = button(target,()=>open(target));
      b.dataset[type] = target;
      if (!index.notes.has(target)) {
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

export function renderVault(surface,app,input,preserve=false,scope="local") {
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
  function ensureWikilinkStyle() {
    if (typeof document === "undefined" || document.getElementById("vault-wikilink-style")) return;
    const style = document.createElement("style");
    style.id = "vault-wikilink-style";
    style.textContent = `
      .vault-ac { display: grid; gap: 2px; margin-top: 4px; padding: 4px; border: 1px solid #49476c; border-radius: 10px; background: #101927; max-height: 12rem; overflow: auto; }
      .vault-ac[hidden] { display: none; }
      .vault-ac button { display: flex; justify-content: space-between; align-items: center; gap: 8px; text-align: left; width: 100%; min-height: 40px; padding: 6px 10px; background: transparent; border-color: transparent; color: #edf4ff; font-size: 14px; }
      .vault-ac button[aria-selected="true"], .vault-ac button:hover { background: #332f56; border-color: #968ace; }
      .vault-ac small { color: #b4c1d6; flex: none; font-size: 12px; }
    `;
    document.head?.append(style);
  }
  ensureWikilinkStyle();
  const acBox = element("div", "vault-ac");
  acBox.setAttribute("role", "listbox");
  acBox.setAttribute("aria-label", "Link suggestions");
  acBox.hidden = true;
  let acMatch = null;
  let acItems = [];
  let acIndex = 0;
  let acTimer = null;
  let acAbort = null;

  function hideAC() {
    acMatch = null;
    acItems = [];
    acIndex = 0;
    acBox.hidden = true;
    acBox.replaceChildren();
    body.setAttribute("aria-expanded", "false");
    if (acTimer) { clearTimeout(acTimer); acTimer = null; }
    if (acAbort) { acAbort.abort(); acAbort = null; }
  }

  function renderAC() {
    if (!acMatch || !acItems.length) {
      acBox.hidden = true;
      acBox.replaceChildren();
      body.setAttribute("aria-expanded", "false");
      return;
    }
    acIndex = Math.max(0, Math.min(acIndex, acItems.length - 1));
    const frag = document.createDocumentFragment();
    acItems.forEach((item, idx) => {
      const opt = element("button", "", "");
      opt.type = "button";
      opt.setAttribute("role", "option");
      opt.setAttribute("aria-selected", String(idx === acIndex));
      opt.append(
        element("span", "", item.label),
        element("small", "", item.source === "graph" ? item.kind : "Note"),
      );
      opt.onmousedown = event => {
        event.preventDefault();
        pickAC(idx);
      };
      opt.onclick = () => pickAC(idx);
      frag.append(opt);
    });
    acBox.replaceChildren(frag);
    acBox.hidden = false;
    body.setAttribute("aria-expanded", "true");
  }

  function pickAC(idx) {
    const item = acItems[idx];
    if (!item || !acMatch) return;
    const completed = applyWikilinkCompletion(body.value, acMatch, item.insert);
    body.value = completed.value;
    draft.content = completed.value;
    if (typeof body.setSelectionRange === "function") {
      body.setSelectionRange(completed.cursor, completed.cursor);
    }
    hideAC();
    changed();
    body.focus();
  }

  function updateAC() {
    const cursor = typeof body.selectionStart === "number" ? body.selectionStart : body.value.length;
    const match = findWikilinkQuery(body.value, cursor);
    if (!match) { hideAC(); return; }
    acMatch = match;
    const localItems = rankLocalWikilinkMatches(notes, s.drafts, match.query, 8);
    acItems = localItems;
    acIndex = 0;
    renderAC();

    if (acTimer) { clearTimeout(acTimer); acTimer = null; }
    if (acAbort) { acAbort.abort(); acAbort = null; }
    const q = match.query.trim();
    const canFetch = typeof fetch === "function" && q.length >= 1 &&
      (typeof navigator !== "object" || navigator.onLine !== false);
    if (!canFetch) return;
    const snapshotQuery = match.query;
    const snapshotStart = match.start;
    acTimer = setTimeout(async () => {
      if (!root.isConnected || !acMatch || acMatch.query !== snapshotQuery || acMatch.start !== snapshotStart) return;
      const controller = typeof AbortController === "function" ? new AbortController() : null;
      acAbort = controller;
      try {
        const res = await fetch("/try/graph/api?q=" + encodeURIComponent(q) + "&scope=graph&limit=8", {
          signal: controller?.signal,
          credentials: "same-origin",
          cache: "no-store",
        });
        if (!res.ok) return;
        const data = await res.json();
        if (!root.isConnected || !acMatch || acMatch.query !== snapshotQuery || acMatch.start !== snapshotStart) return;
        const remote = filterGraphWikilinkResults(data?.items, 8)
          .filter(r => !localItems.some(l => l.insert === r.insert));
        if (remote.length) {
          acItems = [...localItems, ...remote].slice(0, 12);
          renderAC();
        }
      } catch { /* Graceful fallback to local notes when offline or unreachable. */ }
      finally { if (acAbort === controller) acAbort = null; }
    }, 150);
  }

  title.oninput = ()=>{draft.name=title.value;changed();};
  body.oninput = ()=>{draft.content=body.value;changed();updateAC();};
  body.onclick = updateAC;
  body.onkeyup = event => {
    if (["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) updateAC();
  };
  body.onblur = () => { setTimeout(hideAC, 120); };
  body.setAttribute("role", "combobox");
  body.setAttribute("aria-autocomplete", "list");
  body.setAttribute("aria-expanded", "false");

  form.onsubmit = event=>{
    event.preventDefault();
    if (save.disabled) return;
    hideAC();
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
    if (!acBox.hidden && acItems.length && !event.isComposing) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        acIndex = (acIndex + 1) % acItems.length;
        renderAC();
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        acIndex = (acIndex - 1 + acItems.length) % acItems.length;
        renderAC();
        return;
      }
      if (event.key === "Enter" || event.key === "Tab") {
        event.preventDefault();
        pickAC(acIndex);
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        hideAC();
        return;
      }
    }
    if (event.key==="Enter" && (event.ctrlKey || event.metaKey) && !event.isComposing) {
      event.preventDefault();
      form.requestSubmit();
    }
  };
  describe();
  tools.append(save,button("Export .md",()=>download(draft),"vault-export"),discard);
  form.append(title,body,acBox,tools,status);
  pane.append(form);
  if (stored && (stored.links.length || index.incoming.has(stored.name))) {
    pane.append(connections(stored.name,index,follow));
  }
  root.append(side,pane);
  surface.replaceChildren(root);
  return true;
}
