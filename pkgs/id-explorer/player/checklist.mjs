// The Roc guest owns order, edits, conflict resolution and every saved task.
// Transient search and unsubmitted text stay with this instance of the app.
const sessions = new WeakMap();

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
function progress({items,done,list}) {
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
  goal.append(node("small","",list),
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

function calendar(text,list,input) {
  const out = node("div","task-shell");
  out.append(node("h2","",list+" · Calendar tasks"),node("p","","Includes completed tasks. Keep this file private."));
  const download = button("download","Download .ics",()=>{
    const a = node("a");
    a.href = URL.createObjectURL(new Blob([text],{type:"text/calendar;charset=utf-8"}));
    a.download = list+".ics";
    a.click();
    setTimeout(()=>URL.revokeObjectURL(a.href),30000);
  });
  out.append(download,button("back","Back to tasks",()=>input("filter all")),node("pre","",text));
  return out;
}

export function renderChecklist(surface,app,input,preserve=false) {
  if (preserve && surface.querySelector(".task-shell")) return true;
  const r = app.records();
  if (!Array.isArray(r?.tasks)) return false;
  if (r.last_msg.startsWith("BEGIN:VCALENDAR")) {
    surface.replaceChildren(calendar(r.last_msg,r.list,input));
    return true;
  }
  let s = sessions.get(app);
  const key = r.replica+"/"+r.list;
  if (!s || s.key!==key) {
    s = {key,query:"",draft:"",id:"",doneOnly:false};
    sessions.set(app,s);
  }
  if (r.last_msg.startsWith("ADDED ") && s.adding) {
    s.draft = s.id = s.query = "";
    s.doneOnly = false;
  }
  s.adding = false;
  if (!r.editing || s.editing!==r.selected_uid) s.edit = undefined;
  s.editing = r.editing ? r.selected_uid : "";
  if (!r.show_done) s.doneOnly = false;
  const root = node("div","task-shell");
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
  const entry = textField("New task",s.draft,value=>s.draft=value);
  const id = field("id","ID (optional)",s.id);
  id.maxLength = 64;
  id.oninput = ()=>{s.id=id.value;id.setCustomValidity("");};
  add.onsubmit = event=>{
    event.preventDefault();
    const uid = id.value.trim() || "t-"+crypto.randomUUID();
    if (!/^[!-~]{1,64}$/.test(uid) || uid.includes("#")) {
      id.setCustomValidity("Use printable ASCII without spaces or #.");
      id.reportValidity();
      return;
    }
    s.adding = true;
    input(taskForm("add_task",{id:uid,text:entry.value.trim()}));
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
    node("p","","Writers here are separate copies in this app. Sync merges their tasks on this device."),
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
    const edit = button("edit",active?"Cancel":"Edit",()=>{
      if (active) return input("cancel_edit");
      input("select "+t.id);
      input("begin_edit");
      surface.querySelector('[data-form-id="edit_task"] [name="text"]')?.focus();
    });
    row.append(check,title,edit);
    if (active) {
      const form = node("form","task-edit");
      form.dataset.formId = "edit_task";
      const text = textField("Edit task",s.edit ?? t.text,value=>s.edit=value);
      form.onsubmit = event=>{
        event.preventDefault();
        input(taskForm("edit_task",{text:text.value.trim()}));
      };
      form.append(text,button("save","Save edit"));
      const tools = node("div","task-tools");
      for (const [by,name,arrow] of [[-1,"up","↑"],[1,"down","↓"]]) {
        const cmd = moveTask(r.tasks,index,by);
        const b = button(name,arrow,()=>input(cmd),"Move "+name);
        b.disabled = !cmd;
        tools.append(b);
      }
      tools.append(button("delete","Delete",()=>{
        if (confirm("Delete “"+t.text+"” from "+r.list+"?")) input("delete "+t.id);
      }));
      row.append(form,tools,node("small","task-source","Added by "+t.author+" · "+t.id));
    }
    tasks.append(row);
    return row;
  });
  function filterRows() {
    let shown=0;
    rows.forEach((row,i)=>{
      row.hidden = !taskMatches(r.tasks[i],filter,s.query);
      if (!row.hidden) shown++;
    });
    empty.hidden = shown!==0;
    empty.textContent = r.items===0 ? "Add a task to get started." : s.query ? "No matching tasks." :
      filter==="open" ? "No open tasks left." : "No completed tasks yet.";
  }
  search.oninput = ()=>{s.query=search.value;filterRows();};
  filterRows();
  const clear = button("clear","Clear completed",()=>{
    if (confirm("Delete all "+r.done+" completed tasks in "+r.list+", including hidden matches?")) input("clear");
  });
  clear.disabled = !r.done;
  root.append(progress(r),chooserPanel,add,status,nav,search,tasks,empty,clear,
    node("p","task-reminder","Use Save & move below before closing this tab."));
  surface.replaceChildren(root);
  return true;
}
