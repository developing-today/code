// Roc owns Markdown, YAML preservation and the link graph. OBS1 carries
// exact bodies, which the lighter records intentionally leave out.
const sessions = new WeakMap();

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

export function markdownFileName(name) {
  const clean = name.replace(/[\u0000-\u001f\\/:*?"<>|\u202a-\u202e\u2066-\u2069]/gu,"-")
    .replace(/\.md$/i,"").replace(/^[. ]+|[. ]+$/g,"");
  return (Array.from(clean).slice(0,60).join("") || "Untitled")+".md";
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
  const map = element("div","vault-path");
  map.setAttribute("aria-hidden","true");
  map.append(element("span","",sources.length),element("i"),element("strong","",name),
    element("i"),element("span","",links.length));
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
  section.append(map,groups);
  return section;
}

export function renderVault(surface,app,input,preserve=false) {
  if (preserve && surface.querySelector(".vault-shell")) return true;
  const records = app.records();
  const index = indexVault(records,JSON.parse(app.snapshot()));
  if (!index) return false;
  const {notes} = index;
  let session = sessions.get(app);
  if (!session) {
    session = {drafts:new Map(),query:""};
    sessions.set(app,session);
  }
  const s = session;
  // Saved titles are strings. New drafts have distinct Symbol keys so a
  // typed title can never mask an existing note or another draft.
  if (s.pending) {
    const {key,name,content} = s.pending;
    const active = notes.get(records.active_note);
    if (active && (!name || name===active.name) && active.content===content) {
      s.drafts.delete(key);
      s.query = "";
      s.notice = "Saved in this session.";
      s.key = active.name;
    } else {
      s.notice = "Could not verify the save. Your draft is still here.";
    }
    s.pending = null;
  } else if (s.events !== records.events) {
    s.key = records.active_note;
    s.notice = "";
  }
  s.events = records.events;
  if (!notes.has(s.key) && !s.drafts.has(s.key)) {
    s.key = Symbol();
    s.drafts.set(s.key,{name:"",content:""});
  }

  function show(key) {
    if (key === s.key) return;
    // Never leave an empty scratch card behind after a canceled new note.
    const old = s.drafts.get(s.key);
    if (typeof s.key==="symbol" && old && !old.name && !old.content) s.drafts.delete(s.key);
    s.key = key;
    s.notice = "";
    s.query = "";
    if (notes.has(key)) input(JSON.stringify({kind:"Select",name:key}));
    else renderVault(surface,app,input);
    surface.querySelector('[name="name"]')?.focus();
  }
  function create(name) {
    const key = Symbol();
    s.drafts.set(key,{name,content:""});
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
  const draft = s.drafts.get(key) ?? {name:stored.name,content:stored.content};
  const root = element("div","vault-shell");
  const side = element("section","vault-library");
  const top = element("div","vault-head");
  top.append(element("h2","","Notes · "+notes.size),button("New note",()=>create(""),"vault-new"));
  const search = field("input","Search titles and text",s.query);
  search.type = "search";
  search.id = "vault-search";
  const library = element("div","vault-list");
  library.setAttribute("role","navigation");
  library.setAttribute("aria-label","Open note");
  side.append(top,search,library);

  function browse() {
    const list = document.createDocumentFragment();
    function append(id,n) {
      if (!matchesNote(n,s.query)) return;
      const item = button(n.name || "Untitled",()=>show(id));
      if (typeof id==="string") item.dataset.note = id;
      else item.dataset.draft = "";
      if (id===key) item.setAttribute("aria-current","page");
      const tag = s.drafts.has(id) ? "Draft" : notes.get(id).links.length+" ↗";
      item.append(element("small","",tag));
      list.append(item);
    }
    for (const [id,n] of s.drafts) if (typeof id==="symbol") append(id,n);
    for (const [id,n] of notes) append(id,s.drafts.get(id) ?? n);
    if (!list.childElementCount) list.append(element("small","","No matching notes"));
    library.replaceChildren(list);
  }
  search.oninput = ()=>{s.query=search.value;browse();};
  browse();

  const pane = element("section","vault-pane");
  const form = element("form","vault-editor");
  form.dataset.formId = "save_note";
  const title = field("input","Note name",draft.name);
  title.name = "name";
  const body = field("textarea","Write Markdown. Use [[Note name]] to connect another note.",draft.content);
  body.name = "content";
  body.rows = 9;
  body.setAttribute("aria-label","Markdown");
  const save = button("Save note");
  save.className = "primary";
  const tools = element("div","vault-tools");
  const status = element("small","vault-status");
  status.setAttribute("role","status");
  function describe() {
    const copy = stored && draft.name && draft.name!==stored.name;
    save.textContent = copy ? "Save as copy" : "Save note";
    status.textContent = s.notice || (s.drafts.has(key) ?
      "Draft · Only in this tab" : "Saved in this session.");
  }
  function changed() {
    s.notice = "";
    if (stored && draft.name===stored.name && draft.content===stored.content) s.drafts.delete(key);
    else s.drafts.set(key,draft);
    describe();
    browse();
  }
  title.oninput = ()=>{draft.name=title.value;changed();};
  body.oninput = ()=>{draft.content=body.value;changed();};
  form.onsubmit = event=>{
    event.preventDefault();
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
  tools.append(save,button("Export .md",()=>download(draft),"vault-export"));
  form.append(title,body,tools,status);
  pane.append(form,element("p","vault-tip","Save to update [[links]]. Use Save & move below to keep the vault after closing. Drafts stay in this tab."));
  if (stored) pane.append(connections(stored.name,index,follow));
  root.append(side,pane);
  surface.replaceChildren(root);
  return true;
}
