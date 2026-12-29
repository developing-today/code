// Named source documents have their own lifetime. A private backup can
// restore a file to the shelf without opening or evaluating its source.
const maxItems = 48;
const retained = 8;
const store = "notebooks";
const localHint = "Cached in this browser · Sign in to sync notebooks to Cloudflare.";
class ShelfError extends Error {}
class Conflict extends ShelfError {}

function connect(scope) {
  return new Promise((resolve,reject)=>{
    const request = indexedDB.open("id-notebooks/v1"+scope,1);
    request.onupgradeneeded = ()=>{
      const table = request.result.createObjectStore(store,{keyPath:"id"});
      table.createIndex("recent",["updated","id","title","revision"]);
    };
    request.onerror = ()=>reject(request.error);
    request.onblocked = ()=>reject(new ShelfError("Close other Notebook tabs and try again."));
    request.onsuccess = ()=>resolve(request.result);
  });
}

// Check the revision and mutate the document inside one transaction.
// Tabs cannot both replace the same head. Resolve only after commit.
async function access(scope, mode, start) {
  const db = await connect(scope);
  try {
    return await new Promise((resolve,reject)=>{
      const tx = db.transaction(store,mode);
      let result, failure;
      tx.oncomplete = ()=>resolve(result);
      tx.onabort = ()=>reject(failure || tx.error || new Error());
      const run = fn=>event=>{
        try { fn(event?.target?.result); }
        catch (error) { failure=error; tx.abort(); }
      };
      run(()=>start(tx.objectStore(store),run,value=>{result=value;}))();
    });
  } finally { db.close(); }
}

function catalog(scope) {
  return access(scope,"readonly",(table,run,done)=>{
    const rows=[];
    table.index("recent").openKeyCursor(null,"prev").onsuccess=run(cursor=>{
      if (!cursor) return done(rows);
      const [updated,id,title,revision] = cursor.key;
      rows.push({updated,id,title,revision});
      cursor.continue();
    });
  });
}

function current(table,run,expected,then) {
  table.get(expected.id).onsuccess=run(doc=>{
    if (!doc || doc.revision!==expected.revision)
      throw new Conflict("Changed or removed in another tab. Save a copy to keep your edits.");
    then(doc);
  });
}

export function nextDocument(doc, {id,title,source}, automatic, now) {
  title = title.trim();
  if (!title || title.length>80) throw new ShelfError("Enter a notebook name up to 80 characters.");
  if (new TextEncoder().encode(source).length>256*1024)
    throw new ShelfError("The source exceeds 256 KB. Shorten this notebook before saving.");
  const prior = doc?.versions ?? [];
  const previous=prior[0];
  // Keep the previous manual checkpoint. During typing only replace the
  // current automatic checkpoint within the same 30-second window.
  const same=previous && previous.source===source && previous.title===title;
  if (same && (automatic || !previous.automatic)) return doc;
  const coalesce = previous?.automatic && automatic && now>=previous.start && now-previous.start<30000;
  const version={title,source,automatic,updated:now,start:coalesce ? previous.start : now};
  return {id,title,updated:now,revision:(doc?.revision ?? 0)+1,
    versions:[version,...prior.slice(same || coalesce ? 1 : 0)].slice(0,retained)};
}

function write(scope,expected,title,source,automatic) {
  const id=expected?.id ?? Array.from(crypto.getRandomValues(new Uint8Array(16)),b=>b.toString(16).padStart(2,"0")).join("");
  return access(scope,"readwrite",(table,run,done)=>{
    const put = prev=>{
      const next=nextDocument(prev,{id,title,source},automatic,Date.now());
      if (!prev) table.add(next);
      else if (next!==prev) table.put(next);
      done({id,revision:next.revision});
    };
    if (expected) current(table,run,expected,put);
    else table.count().onsuccess=run(n=>{
      if (n>=maxItems) throw new ShelfError("All 48 notebook slots are in use. Export a notebook before removing it.");
      put(null);
    });
  });
}

function element(tag,text,cls) {
  const node=document.createElement(tag);
  if (cls) node.className=cls;
  if (text!==undefined) node.textContent=text;
  return node;
}
function button(label,click) {
  const b=element("button",label);
  b.type="button";
  b.onclick=click;
  return b;
}
const when = value => new Date(value).toLocaleString(undefined,{dateStyle:"medium",timeStyle:"medium"});

export function mountLibrary({capture,read,open,canReplace,busy,unsaved,saved,scope=""}) {
  let active=null, generation=0, change=0, timer, saving=false, queued=false, editing=false, blocked=false;
  let rows=[], request=0;
  const root=element("section",undefined,"nb-library");
  root.setAttribute("aria-label","Notebook files");
  const title=element("input");
  title.type="text";
  title.maxLength=80;
  title.placeholder="Untitled notebook";
  title.setAttribute("aria-label","Notebook name");
  title.autocomplete="off";
  const message=element("span","Name your notebook to keep cached versions and sync when signed in.","nb-storage");
  message.setAttribute("role","status");
  const list=element("details");
  const summary=element("summary","Notebooks");
  const search=element("input");
  search.type="search";
  search.placeholder="Find a notebook";
  search.setAttribute("aria-label",search.placeholder);
  const results=element("div",undefined,"nb-results");
  const save=button("Save notebook",()=>persist());
  save.className="primary";
  save.setAttribute("aria-keyshortcuts","Control+S Meta+S");
  const copy=button("Save a copy",()=>persist(false,true));
  const controls=element("div",undefined,"row");
  controls.append(title,save,copy);
  const hint=document.body.hasAttribute("data-private-saves")
    ? "Notebooks cache locally and sync automatically to Cloudflare." : localHint;
  list.append(summary,element("p",hint+" Up to eight versions per notebook."),search,results);
  root.append(controls,message,list);

  function status() {
    save.disabled=copy.disabled=saving;
    save.textContent=active ? "Save version" : "Save notebook";
    copy.hidden=!active;
  }
  function fail(e) {
    message.textContent=e instanceof ShelfError ? e.message :
      e?.name==="QuotaExceededError" ? "Storage full. Your open work is unchanged. Export a file." :
      "Device storage unavailable. Work here and export a file instead.";
  }
  let catalogError;
  function reset(name="") {
    generation++;
    clearTimeout(timer);
    active=null;
    queued=editing=blocked=false;
    title.value=name;
    search.value="";
    list.open=false;
    if (catalogError) fail(catalogError);
    else message.textContent="Name your notebook to keep cached versions and sync when signed in.";
    status();
  }
  async function persist(automatic=false,fork=false) {
    if (automatic && (!active || blocked || !editing)) return;
    if (saving) { queued=true; return; }
    clearTimeout(timer);
    const epoch=generation, token=change;
    saving=true;
    status();
    try {
      const name=title.value.trim();
      if (!name) { if (!automatic) title.focus(); throw new ShelfError("Enter a name before saving."); }
      let source;
      try { source=capture(); read(source); }
      catch (error) { throw new ShelfError(error.message); }
      const target=await write(scope,fork ? null : active,name,source,automatic);
      globalThis.idSaveChanged?.("notebook",target.id);
      if (generation!==epoch) return;
      active=target;
      blocked=false;
      if (token===change) {
        editing=false;
        saved();
        message.textContent="Cached locally · Automatic sync on";
      } else queued=true;
      refresh();
    } catch(e) {
      if (generation===epoch) { blocked=e instanceof Conflict; fail(e); }
    } finally {
      saving=false;
      status();
      if (queued) { queued=false; schedule(); }
    }
  }
  function schedule() {
    clearTimeout(timer);
    if (active && editing && !blocked) timer=setTimeout(()=>persist(true),550);
  }
  function dirty() {
    change++;
    editing=true;
    if (active && !blocked) message.textContent="Saving edits…";
    schedule();
  }
  title.oninput=()=>{unsaved(); dirty();};
  title.onkeydown=e=>{
    if (e.key==="Enter" && !e.isComposing) { e.preventDefault(); persist(); }
  };
  async function openVersion(row,index=0) {
    if (busy() || saving) { message.textContent="Finish the current operation first."; return; }
    const epoch=generation, token=change;
    try {
      const doc=await access(scope,"readonly",(table,run,done)=>current(table,run,row,done));
      const version=doc.versions[index];
      const draft=read(version.source);
      if (epoch!==generation || token!==change || busy() || saving || !canReplace()) return;
      // Open history as an independent copy. Nothing can roll back the head
      // silently, including the next autosave.
      reset(index ? (version.title+" copy").slice(0,80) : doc.title);
      open(draft);
      if (!index) {
        active={id:doc.id,revision:doc.revision};
        editing=false;
        saved();
      }
      message.textContent=index ? "Earlier version opened as a copy. Choose Save notebook to keep it." :
        "Opened from local cache · Automatic sync on";
      status();
      list.open=false;
    } catch(e) { fail(e); refresh(); }
  }
  async function remove(row) {
    if (busy() || saving || !confirm("Remove “"+row.title+"” and its saved versions from this device?")) return;
    try {
      await access(scope,"readwrite",(table,run)=>current(table,run,row,()=>table.delete(row.id)));
      globalThis.idSaveChanged?.("notebook",row.id,true);
      if (active?.id===row.id) { reset(title.value); unsaved(); }
      message.textContent="Removed from this device. The editor is unchanged.";
      refresh();
    } catch(e) { fail(e); refresh(); }
  }
  function render() {
    results.replaceChildren();
    const query=search.value.trim().toLowerCase();
    for (const row of rows.filter(r=>r.title.toLowerCase().includes(query))) {
      const item=element("article");
      const bar=element("div",undefined,"row");
      const label=button(row.title,()=>openVersion(row));
      label.className="nb-open";
      bar.append(label,button("Remove",()=>remove(row)));
      const versions=element("details");
      versions.append(element("summary","Versions · "+when(row.updated)));
      versions.ontoggle=async()=>{
        if (!versions.open || versions.children.length>1) return;
        try {
          const doc=await access(scope,"readonly",(table,run,done)=>current(table,run,row,done));
          doc.versions.forEach((v,i)=>versions.append(button(
            (i===0 ? "Current" : "Open copy")+" · "+when(v.updated)+" · "+(v.automatic ? "Auto" : "Manual"),
            ()=>openVersion(row,i))));
        } catch(e) { fail(e); refresh(); }
      };
      item.append(bar,versions);
      results.append(item);
    }
    if (!results.childElementCount) results.append(element("p",query ? "No matching notebooks." : "Save a named notebook to see it here."));
  }
  async function refresh() {
    const token=++request;
    try {
      const items=await catalog(scope);
      if (token!==request) return;
      catalogError=null;
      rows=items;
      summary.textContent="Notebooks · "+rows.length;
      if (list.open) render();
    } catch(e) {
      if (token===request) {
        catalogError=e;
        fail(e);
      }
    }
  }
  search.oninput=render;
  list.ontoggle=()=>{ if (list.open) refresh(); };
  document.addEventListener("visibilitychange",()=>{
    if (document.hidden) persist(true);
    else refresh();
  });
  window.addEventListener("pagehide",()=>persist(true));
  window.addEventListener("id-saves-restored",e=>{ if (e.detail?.kind==="notebook") refresh(); });
  status();
  refresh();
  return {root,reset,dirty,save:()=>persist(),editing:()=>editing,name:()=>title.value.trim()};
}
