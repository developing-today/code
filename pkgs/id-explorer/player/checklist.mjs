// Roc owns task state and merges. Only unfinished forms stay in the browser.
import {browserDrafts} from "./vault.mjs";
import { encodeSave, SaveError, stageCopy } from "./saves.mjs";

const sessions = new WeakMap();
const prefix = scope=>"id.task-draft/v1/"+encodeURIComponent(scope)+"/";
export function forgetTaskDrafts(scope="local") {
  return browserDrafts(prefix(scope)).clear();
}

// A successful guest command alone doesn't mean the new list was persisted.
export function confirmTaskSave(app) {
  const pending = sessions.get(app)?.waiting;
  if (!pending) return;
  for (const [draft,shelf] of pending) {
    if (shelf.remove(draft)) pending.delete(draft);
  }
}

function workspace(app,r,scope) {
  let session = sessions.get(app);
  if (session?.scope!==scope) {
    session = {scope,lists:new Map(),waiting:new Map(),locale:"en-US"};
    sessions.set(app,session);
  }
  const key = encodeURIComponent(r.replica)+"/"+encodeURIComponent(r.list)+"/";
  if (!session.lists.has(key)) {
    const shelf = browserDrafts(prefix(scope)+key);
    const batchShelf = browserDrafts(prefix(scope)+"~paste/"+key);
    const batches = batchShelf.load();
    const forms = shelf.load();
    session.lists.set(key,{key,shelf,drafts:forms.drafts,warning:forms.warning || batches.warning,
      batchShelf,batches:batches.drafts,transfer:!!batches.drafts.length,query:"",doneOnly:false});
  }
  const s = session.lists.get(key);
  s.locale = session.locale;
  s.setLocale = locale => { session.locale = locale; };
  if (s.pending) {
    const {draft,verb,id,text} = s.pending;
    if (r.last_msg.startsWith(verb+" "+id+" ") && r.tasks.some(t=>t.id===id && t.text===text)) {
      if (draft.id) session.waiting.set(draft,s.shelf);
      s.drafts = s.drafts.filter(d=>d!==draft);
      if (verb==="ADDED") {
        s.query = "";
        s.doneOnly = false;
      }
    }
    s.pending = null;
  }
  return s;
}

// A move or a checkbox toggle doesn't invalidate an edit. A changed text,
// creator or conflict state does. Never attach two edits to the same row.
const version = t=>JSON.stringify([t.author,t.text,t.conflicts.includes("text")]);
function matchDrafts(drafts,tasks) {
  const byId = new Map(tasks.map(t=>[t.id,t]));
  const edits = new Map(), others = [];
  let addition;
  for (const d of drafts) {
    const task = byId.get(d.name);
    if (d.base===null && !addition) addition = d;
    else if (task && d.base?.name===task.id && d.base.content===version(task) && !edits.has(task.id)) {
      edits.set(task.id,d);
    } else others.push(d);
  }
  return {addition,edits,others};
}

function describeDraft(s,draft,label) {
  const active = s.drafts.includes(draft);
  label.classList.toggle("task-warning",active && !draft.kept);
  const message = !active ? "" : !draft.kept ? "Draft only in this tab. Copy it before closing."
    : draft.recovered ? "Recovered draft from this browser." : "Draft saved in this browser.";
  if (label.textContent!==message) label.textContent = message;
  label.hidden = !active;
}
function changeDraft(s,draft,label,unchanged) {
  if (unchanged && s.shelf.remove(draft)) {
    s.drafts = s.drafts.filter(d=>d!==draft);
  } else {
    if (!s.drafts.includes(draft)) s.drafts.unshift(draft);
    s.shelf.write(draft);
  }
  describeDraft(s,draft,label);
}

export function taskMatches(task,filter,query) {
  if (filter === "done" && !task.done || filter === "open" && task.done) return false;
  const needle = query.trim().toLowerCase();
  return !needle || [task.text,task.id,task.author].some(s=>s.toLowerCase().includes(needle));
}

// Roc inserts after removing the moving item. Choose an anchor in the
// original ordering, including when the new place is first or last.
export function moveTask(tasks,index,by) {
  const target = index+by;
  if (!Number.isInteger(index) || ![-1,1].includes(by) || !tasks[index] || !tasks[target]) return null;
  const anchor = by>0 ? tasks[target] : tasks[target-1];
  return "move "+tasks[index].id+(anchor ? " after "+anchor.id : " top");
}

export function taskForm(form,values) {
  return JSON.stringify({form_id:form,action_id:form==="edit_task"?"save_edit":"add_task",values});
}

// Flat text interchange, separate from a full backup with writer history.
// Escape inline Markdown (including raw HTML) before sharing task titles.
export function taskMarkdown(tasks) {
  return tasks.map(({text,done})=>"- ["+(done?"x":" ")+"] "+
    text.replace(/[\r\n]+/g," ").replace(/[\\`*_~<>!&|()\[\]]/g,"\\$&")+"\n").join("");
}

const titleKey = text=>text.trim().normalize("NFC").toLowerCase().replace(/\s+/g," ");

export function taskPlan(source,tasks) {
  if (source.length > 65536 || new TextEncoder().encode(source).length > 65536)
    throw new SaveError("Paste a smaller batch, up to 64 KB.");
  const seen = new Set(tasks.map(t=>titleKey(t.text)));
  const additions = [];
  let duplicates = 0;
  for (const [index,raw] of source.split(/\r\n?|\n/).entries()) {
    const line = raw.trim();
    if (!line || /^#{1,6}(?:\s|$)/.test(line)) continue;
    const item = line.replace(/^(?:[-+*•]|\d+[.)])(?:\s+|$)/,"");
    const box = item.match(/^\[([ xX])\](?:\s+|$)/);
    const text = box ? item.slice(box[0].length).replace(/\\([\\`*_~<>!&|()\[\]])/g,"$1") : item;
    if (!text || text.length>1024 || /[\x00-\x1f\x7f]/.test(text))
      throw new SaveError("Check line "+(index+1)+". Use 1–1,024 characters without tabs or control characters.");
    const key = titleKey(text);
    if (seen.has(key)) { duplicates++; continue; }
    seen.add(key);
    additions.push({text,done:!!box && box[1]!==" "});
    if (tasks.length+additions.length>500)
      throw new SaveError("This list has room for "+(500-tasks.length)+" more tasks. Split the list before adding.");
  }
  return {additions,duplicates};
}

// Use the same form and checkbox operations as a single edit. Work on an
// isolated guest, yielding on long lists. Never commit a partial import.
export async function stageTasks(original,additions,{instantiate,player,meta},progress) {
  const next = await stageCopy(original,instantiate);
  const before = next.records();
  const added = [];
  for (const {text,done} of additions) {
    const id = "t-"+crypto.randomUUID();
    next.update(player,taskForm("add_task",{id,text}));
    if (done) next.update(player,"check "+id);
    added.push({id,text,done});
    if (added.length%8===0) {
      await new Promise(resolve=>setTimeout(resolve,0));
      progress?.(added.length);
    }
  }
  next.update(player,"filter all");
  const after = next.records();
  const expected = before.tasks.concat(added);
  if (after.list!==before.list || after.replica!==before.replica ||
      expected.length!==after.tasks.length || expected.some(({id,text,done},i)=>{
        const task=after.tasks[i];
        return task.id!==id || task.text!==text || task.done!==done;
      })) throw new SaveError("Some tasks could not be added exactly. Check the list and try again.");
  const snapshot = next.snapshot();
  await encodeSave(meta,snapshot);
  return stageCopy(snapshot,instantiate);
}

function node(tag,cls,text) {
  const el = document.createElement(tag);
  if (cls) el.className = cls;
  if (text != null) el.textContent = text;
  return el;
}
function button(op,text,fn,label) {
  const el = node("button","",text);
  el.type = fn ? "button" : "submit";
  if (fn) el.onclick = fn;
  el.dataset.op = op;
  if (label) {
    el.setAttribute("aria-label",label);
    el.title = label;
  }
  return el;
}
function field(name,label,value="") {
  const el = node("input");
  el.name = name;
  el.value = value;
  el.placeholder = label;
  el.setAttribute("aria-label",label);
  el.autocomplete = "off";
  return el;
}
function textField(label,initial,store) {
  const el = field("text",label,initial);
  el.required = true;
  el.maxLength = Math.max(1024,initial.length);
  el.oninput = ()=>{
    el.setCustomValidity(el.value.trim() ? "" : "Please enter a task.");
    store(el.value);
  };
  return el;
}
function progress({items,done,list},localizedCount) {
  const head = node("div","task-summary");
  const value = items ? Math.round(100*done/items) : 0;
  const meter = node("div","task-meter");
  meter.id = "task-progress";
  meter.setAttribute("role","progressbar");
  meter.setAttribute("aria-label",list+" completion");
  meter.setAttribute("aria-valuenow",String(value));
  meter.setAttribute("aria-valuetext",done+" of "+items+" tasks complete");
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns,"svg");
  svg.setAttribute("viewBox","0 0 80 80");
  svg.setAttribute("aria-hidden","true");
  for (const cls of ["track","fill"]) {
    const circle = document.createElementNS(ns,"circle");
    for (const [name,v] of Object.entries({cx:40,cy:40,r:35,pathLength:100,class:cls})) circle.setAttribute(name,v);
    if (cls==="fill") circle.setAttribute("stroke-dasharray",value+" 100");
    svg.append(circle);
  }
  meter.append(svg,node("strong","",value+"%"));
  const goal = node("div");
  const left = items-done;
  const localizedCountNode = node("small","task-locale-count",localizedCount.text);
  if (localizedCount.resolvedLocale) localizedCountNode.lang = localizedCount.resolvedLocale;
  localizedCountNode.dir = "auto";
  goal.append(node("small","",list),
    localizedCountNode,
    node("h2","",!items?"Start your list":!left?"All done":left+(left===1?" task left":" tasks left")),
    node("span","",done+" of "+items+" completed"));
  head.append(meter,goal);
  return head;
}
function chooser(op,heading,current,names,input) {
  const form = node("form","task-choice");
  const picker = node("select");
  picker.setAttribute("aria-label",heading);
  for (const name of new Set([current,...names])) picker.add(new Option(name,name));
  picker.onchange = ()=>input(op+" "+picker.value);
  const name = field("name","New "+heading.toLowerCase());
  name.required = true;
  name.maxLength = 32;
  name.pattern = "[a-z0-9_\\-]{1,32}";
  name.title = "Use lowercase letters, numbers, underscores or hyphens.";
  name.autocapitalize = "none";
  form.onsubmit = event=>{
    event.preventDefault();
    input(op+" "+name.value);
  };
  form.append(node("strong","",heading),picker,name,button("new-"+op,"Open"));
  return form;
}

function downloadText(text,filename,type) {
  const a = node("a");
  a.href = URL.createObjectURL(new Blob([text],{type:type+";charset=utf-8"}));
  a.download = filename;
  a.click();
  setTimeout(()=>URL.revokeObjectURL(a.href),30000);
}

function calendar(text,list,input) {
  const out = node("div","task-shell");
  out.append(node("h2","",list+" · Calendar tasks"),node("p","","Includes completed tasks. Keep this file private."));
  const download = button("download","Download .ics",()=>downloadText(text,list+".ics","text/calendar"));
  out.append(download,button("back","Back to tasks",()=>input("filter all")),node("pre","",text));
  return out;
}

function transferPanel(app,r,s,host) {
  const panel=node("details","task-options");
  panel.id="task-transfer";
  panel.open=!!s.transfer;
  panel.ontoggle=()=>{ if (panel.isConnected) s.transfer=panel.open; };
  const content=node("div","task-transfer-body");
  const paste=node("textarea");
  paste.id="task-paste";
  const batch=s.batches[0] ?? {name:"paste",content:"",base:null};
  paste.value=batch.content;
  const saved=node("small","task-reminder");
  saved.setAttribute("role","status");
  const drafts={shelf:s.batchShelf,drafts:s.batches};
  describeDraft(drafts,batch,saved);
  paste.rows=4;
  paste.placeholder="- [ ] Pick up groceries\n- [x] Return books";
  const label=node("label","","Paste one task per line into "+r.list);
  label.htmlFor=paste.id;
  const note=node("p","",s.result);
  note.id="task-transfer-note";
  note.setAttribute("role","status");
  const preview=node("ul","task-preview");
  preview.setAttribute("aria-label","New tasks");
  const add=button("import-tasks","Add to list",async()=>{
    add.disabled=paste.disabled=true;
    try {
      const original=app.snapshot();
      const {additions}=taskPlan(paste.value,r.tasks);
      const report=n=>{
        if (!panel.isConnected || (n===additions.length && app.snapshot()!==original))
          throw new SaveError("The list changed. Review the preview and try again.");
        note.textContent="Checking "+n+" of "+additions.length+"…";
      };
      report(0);
      const candidate=await stageTasks(original,additions,host,report);
      report(additions.length);
      // Transfer all lists and unfinished forms to the staged guest. Keep
      // the previous session intact if committing the new guest fails.
      const previous=sessions.get(app);
      const lists=new Map(previous.lists), waiting=new Map(previous.waiting);
      if (batch.id) waiting.set(batch,s.batchShelf);
      lists.set(s.key,{...s,batches:s.batches.filter(d=>d!==batch),transfer:true,query:"",doneOnly:false,
        result:"Added "+additions.length+" to "+r.list+"."});
      sessions.set(candidate,{...previous,lists,waiting});
      host.commit(candidate);
      document.querySelector("#task-transfer-note")?.focus({preventScroll:true});
    } catch (error) {
      paste.disabled=add.disabled=false;
      note.classList.add("task-warning");
      note.textContent=(error instanceof SaveError ? error.message : "Unable to add this batch.")+
        " Your tasks are unchanged.";
    }
  });
  note.tabIndex=-1;
  add.className="primary";
  function previewPaste() {
    preview.replaceChildren();
    note.classList.remove("task-warning");
    add.disabled=true;
    if (r.editing) {
      note.textContent="Finish editing the current task before adding a list.";
      return;
    }
    if (!paste.value.trim()) { note.textContent=s.result || ""; return; }
    try {
      const {additions,duplicates}=taskPlan(paste.value,r.tasks);
      const done=additions.filter(t=>t.done).length;
      note.textContent=(additions.length-done)+" open · "+done+" done · "+duplicates+" duplicates skipped";
      for (const task of additions) {
        const item=node("li");
        item.append(node("span","",task.done?"✓":"○"),node("span","",task.text));
        preview.append(item);
      }
      add.disabled=!additions.length;
    } catch (error) {
      note.classList.add("task-warning");
      note.textContent=error.message;
    }
  }
  paste.oninput=()=>{
    s.result="";
    batch.content=paste.value;
    changeDraft(drafts,batch,saved,!batch.content);
    s.batches=drafts.drafts;
    previewPaste();
  };
  previewPaste();
  s.result="";

  let visible=[];
  const count=node("small");
  const download=button("download-tasks","Download .md",()=>
    downloadText(taskMarkdown(visible),r.list+".md","text/markdown"));
  const copied=node("p");
  copied.setAttribute("role","status");
  const copy=button("copy-tasks","Copy Markdown",async()=>{
    try {
      await navigator.clipboard.writeText(taskMarkdown(visible));
      copied.textContent="Copied the visible tasks.";
    } catch { copied.textContent="Clipboard unavailable. Download the Markdown file instead."; }
  });
  const actions=node("div","task-transfer-actions");
  actions.append(copy,download);
  content.append(label,paste,saved,node("small","","Use bullets or checkboxes. Headings and duplicate titles are skipped, including matches in hidden tasks."),
    note,preview,add,count,actions,copied);
  panel.append(node("summary","","Paste a list or export Markdown"),content);
  return {panel,show(tasks) {
    visible=tasks;
    count.textContent="Export "+tasks.length+" of "+r.tasks.length+" tasks with checkmarks. Filters and search apply.";
    copied.textContent="";
    copy.disabled=download.disabled=!tasks.length;
  }};
}

function localePicker(localization,s,redraw) {
  if (!localization) return null;
  const metadata = localization.metadata;
  const resolved = localization.resolve(s.locale,"checklist-title",{name:"todo"});
  const panel = node("section","task-locale");
  panel.dataset.appId = metadata.app_id;
  panel.dataset.appRelease = metadata.app_release;
  panel.dataset.selectedLocale = s.locale;
  const label = node("label","","Display language");
  label.htmlFor = "checklist-locale";
  const picker = node("select");
  picker.id = "checklist-locale";
  picker.setAttribute("aria-label","Checklist display language");
  for (const locale of localization.locales) picker.add(new Option(locale.label,locale.id));
  picker.value = s.locale;
  picker.onchange = ()=>{ s.locale = picker.value; s.setLocale(picker.value); redraw(); };
  const provenance = node("small","task-locale-provenance");
  provenance.setAttribute("role","status");
  provenance.dataset.status = resolved.status;
  provenance.dataset.locale = s.locale;
  provenance.textContent = resolved.publisherId
    ? `${metadata.app_id} ${metadata.app_release} · ${resolved.resolvedLocale} · ${resolved.source} ${resolved.overlayId} · Publisher: ${resolved.publisherId}`
    : `${metadata.app_id} ${metadata.app_release} · ${resolved.resolvedLocale} · ${resolved.source}`;
  panel.append(label,picker,provenance);
  return panel;
}

export function renderChecklist(surface,app,input,preserve=false,scope="local",host) {
  if (preserve && sessions.get(app)?.scope===scope && surface.querySelector(".task-shell")) return true;
  const r = app.records();
  if (!Array.isArray(r?.tasks)) return false;
  if (r.last_msg.startsWith("BEGIN:VCALENDAR")) {
    surface.replaceChildren(calendar(r.last_msg,r.list,input));
    return true;
  }
  const s = workspace(app,r,scope);
  const localization = host?.localization;
  const locale = localization ? s.locale : "en-US";
  const titleMessage = localization?.resolve(locale,"checklist-title",{name:r.list});
  const countMessage = localization?.resolve(locale,"checklist-item-count",{count:r.items});
  const {addition,edits,others} = matchDrafts(s.drafts,r.tasks);
  function redraw() { renderChecklist(surface,app,input,false,scope,host); }
  function discard(draft) {
    if (!confirm("Discard this draft? Saved tasks will stay intact.")) return;
    if (s.shelf.remove(draft)) s.drafts = s.drafts.filter(d=>d!==draft);
    else s.warning = "Could not remove this draft from the browser.";
    redraw();
  }
  if (!r.show_done) s.doneOnly = false;
  const root = node("div","task-shell");
  if (localization) {
    root.dataset.appId = localization.metadata.app_id;
    root.dataset.appRelease = localization.metadata.app_release;
    root.dataset.selectedLocale = locale;
  }
  const status = node("p","task-feedback");
  status.setAttribute("role","status");
  const note = r.last_msg;
  if (note.startsWith("ERROR:")) {
    status.classList.add("task-warning");
    status.textContent = note.startsWith("ERROR: id_taken") ?
      "That ID is already in use. Leave it blank to generate a new one." : note.replaceAll("_"," ");
  } else if (/^(COMMANDS|CONFLICTS|LISTS|SYNCED|BYE)/.test(note)) status.textContent = note;
  const add = node("form","task-add");
  add.dataset.formId = "add_task";
  const draft = addition ?? {name:"",content:"",base:null};
  const saved = node("small","task-reminder");
  saved.setAttribute("role","status");
  const drop = button("discard-add","Discard draft",()=>discard(draft));
  function change() {
    changeDraft(s,draft,saved,!draft.content && !draft.name);
    drop.hidden = saved.hidden;
  }
  describeDraft(s,draft,saved);
  drop.hidden = saved.hidden;
  const entry = textField("New task",draft.content,value=>{draft.content=value;change();});
  const id = field("id","ID (optional)",draft.name);
  id.maxLength = 64;
  id.oninput = ()=>{draft.name=id.value;id.setCustomValidity("");change();};
  add.onsubmit = event=>{
    event.preventDefault();
    const uid = id.value.trim() || "t-"+crypto.randomUUID();
    if (!/^[!-~]{1,64}$/.test(uid) || uid.includes("#")) {
      id.setCustomValidity("Use printable ASCII without spaces or #.");
      id.reportValidity();
      return;
    }
    const text = entry.value.trim();
    s.pending = {draft,verb:"ADDED",id:uid,text};
    input(taskForm("add_task",{id:uid,text}));
  };
  const submit = button("add","Add task");
  submit.className = "primary";
  add.append(entry,id,submit);
  const chooserPanel = node("details","task-options");
  chooserPanel.open = !!s.options;
  chooserPanel.ontoggle = ()=>{if (chooserPanel.isConnected) s.options=chooserPanel.open;};
  chooserPanel.append(node("summary","","Lists & local writers · "+r.replica),
    chooser("list","List",r.list,["todo",...r.list_names],input),
    chooser("as","Writer",r.replica,r.writers,input),
    node("p","","Writers here are separate copies in this app. Sync merges their tasks in the local cache."),
    button("sync","Sync all writers",()=>input("syncall")),
    node("p","","Use lowercase letters, digits, hyphens or underscores for list and writer names."));
  const nav = node("div","task-filters");
  const filter = !r.show_done ? "open" : s.doneOnly ? "done" : "all";
  for (const [key,label,count] of [["all","All",r.items],["open","Open",r.items-r.done],["done","Done",r.done]]) {
    const b = button("filter",label+" "+count,()=>{
      s.doneOnly = key==="done";
      input("filter "+(key==="open"?"open":"all"));
    });
    b.dataset.filter = key;
    b.setAttribute("aria-pressed",String(key===filter));
    nav.append(b);
  }
  const search = field("query","Search tasks, IDs or writers",s.query);
  search.id = "task-search";
  search.type = "search";
  const tasks = node("ul","task-list");
  const empty = node("p","task-empty");
  const rows = r.tasks.map((t,index)=>{
    const row = node("li","task-row");
    row.dataset.task = t.id;
    const check = button("toggle",t.done?"✓":"",()=>input((t.done?"uncheck ":"check ")+t.id),t.text);
    check.setAttribute("role","checkbox");
    check.setAttribute("aria-checked",String(t.done));
    const title = node("div","task-name");
    title.append(node("span","",t.text));
    if (t.conflicts.length) title.append(node("small","task-warning","Conflict · "+t.conflicts.join(", ")));
    const active = r.editing && t.id===r.selected_uid;
    const revision = edits.get(t.id);
    const edit = button("edit",active?"Close":revision?"Resume edit":"Edit",()=>{
      if (active) return input("cancel_edit");
      input("select "+t.id);
      input("begin_edit");
      surface.querySelector('[data-form-id="edit_task"] [name="text"]')?.focus();
    });
    row.append(check,title,edit);
    if (active) {
      const form = node("form","task-edit");
      form.dataset.formId = "edit_task";
      const editDraft = revision ?? {name:t.id,content:t.text,base:{name:t.id,content:version(t)}};
      const label = node("small","task-source");
      label.setAttribute("role","status");
      const dropEdit = button("discard-edit","Discard",()=>discard(editDraft));
      describeDraft(s,editDraft,label);
      dropEdit.hidden = label.hidden;
      const text = textField("Edit task",editDraft.content,value=>{
        editDraft.content = value;
        changeDraft(s,editDraft,label,value===t.text);
        dropEdit.hidden = label.hidden;
      });
      form.onsubmit = event=>{
        event.preventDefault();
        if (t.conflicts.includes("text") && !confirm("Replace all conflicting versions with this text?")) return;
        const value = text.value.trim();
        s.pending = {draft:editDraft,verb:"EDITED",id:t.id,text:value};
        input(taskForm("edit_task",{text:value}));
      };
      form.append(text,button("save","Save edit"));
      const tools = node("div","task-tools");
      for (const [by,name,arrow] of [[-1,"up","↑"],[1,"down","↓"]]) {
        const cmd = moveTask(r.tasks,index,by);
        const b = button(name,arrow,()=>input(cmd),"Move "+name);
        b.disabled = !cmd;
        tools.append(b);
      }
      tools.append(dropEdit,button("delete","Delete",()=>{
        if (confirm("Delete “"+t.text+"” from "+r.list+"?")) input("delete "+t.id);
      }));
      row.append(form,label,tools,node("small","task-source","Added by "+t.author+" · "+t.id));
    }
    tasks.append(row);
    return row;
  });
  const transfer=host && transferPanel(app,r,s,host);
  function filterRows() {
    const visible=[];
    rows.forEach((row,i)=>{
      row.hidden = !taskMatches(r.tasks[i],filter,s.query);
      if (!row.hidden) visible.push(r.tasks[i]);
    });
    transfer?.show(visible);
    empty.hidden = visible.length!==0;
    const emptyMessage = r.items===0 && localization
      ? localization.resolve(locale,"checklist-empty-state") : null;
    empty.textContent = emptyMessage?.text ?? (r.items===0 ? "Add a task to get started." : s.query ? "No matching tasks." :
      filter==="open" ? "No open tasks left." : "No completed tasks yet.");
    if (emptyMessage) {
      empty.lang = emptyMessage.resolvedLocale;
      empty.dir = "auto";
      empty.dataset.fallback = emptyMessage.status.includes("fallback") ? emptyMessage.status : "none";
    } else {
      empty.removeAttribute("lang");
      delete empty.dataset.fallback;
    }
  }
  search.oninput = ()=>{s.query=search.value;filterRows();};
  filterRows();
  const clear = button("clear","Clear completed",()=>{
    if (confirm("Delete all "+r.done+" completed tasks in "+r.list+", including hidden matches?")) input("clear");
  });
  clear.disabled = !r.done;
  const title = node("h1","task-title",titleMessage?.text ?? `Checklist: ${r.list}`);
  if (titleMessage) {
    title.lang = titleMessage.resolvedLocale;
    title.dir = "auto";
  }
  if (localization) root.append(localePicker(localization,s,redraw),title);
  else root.append(title);
  root.append(progress(r,countMessage ?? {text:`${r.items} ${r.items===1?"item":"items"}`}),chooserPanel,add,status,saved,drop);
  if (s.warning) root.append(node("p","task-warning",s.warning));
  for (const other of others) {
    const card = node("div","task-recovery");
    card.append(node("small","task-warning",other.base ?
      "Separate edit · "+other.name+" changed, was removed or has another draft." : "Another new task draft"),
      node("p","",other.content || other.name),
      button("recover","Use as new task",()=>{
        // Preserve the current input as a separate draft when switching.
        if (other.base) other.name = "";
        other.base = null;
        s.drafts = [other,...s.drafts.filter(d=>d!==other)];
        s.shelf.write(other);
        redraw();
        surface.querySelector(".task-add [name=text]")?.focus();
      }),
      button("discard","Discard",()=>discard(other)));
    root.append(card);
  }
  if (transfer) root.append(transfer.panel);
  root.append(nav,search,tasks,empty,clear);
  surface.replaceChildren(root);
  return true;
}
