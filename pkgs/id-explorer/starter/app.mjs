import { WebWasmApp } from "./runtime.mjs";
import { calculate, parseFile, validate } from "./model.mjs";

import { tools } from "./tools.mjs";
import { csv } from "./tables/table.mjs";
import { comparisonTable, maxOptions, summary, workspaceText, readWorkspace, workspaceFormat, maxWorkspaceBytes } from "./compare.mjs";

const byId = id => document.getElementById(id);
if (globalThis.idSaveStorage) {
  document.querySelector("main .intro").textContent =
    "Your inputs and pins save locally. Launchpad backs them up privately by default. Anyone using this profile can open local copies.";
}
function element(tag,text,cls) {
  const el = document.createElement(tag);
  if (text) el.textContent = text;
  if (cls) el.className = cls;
  return el;
}

function buildForm(tool) {
  const form = element("form");
  form.id = tool.id;
  form.hidden = true;
  form.append(element("h2",tool.heading));
  if (tool.help) form.append(element("p",tool.help));
  let pair;
  for (const [i,field] of tool.fields.entries()) {
    const label = element("label",field.label);
    const input = element("input");
    input.type = field.type;
    input.name = field.name;
    input.required = true;
    input.defaultValue = field.example;
    if (field.type === "number") {
      input.inputMode = field.digits ? "decimal" : "numeric";
      input.min = String(field.min);
      input.max = String(field.max);
      input.step = String(1 / 10**field.digits);
    }
    label.append(input);
    if (!i && tool.fields.length%2) {
      form.append(label);
    } else {
      if (!pair || pair.childElementCount===2) {
        pair = element("div",null,"pair");
        form.append(pair);
      }
      pair.append(label);
    }
  }
  if (tool.id === "recipe-scaler") {
    const list = element("div");
    list.id = "ingredients";
    const add = element("button","+ Ingredient");
    add.type = "button";
    add.id = "add";
    form.append(list,add);
  }
  form.append(element("button",tool.action,"primary"));
  if (tool.note) form.append(element("p",tool.note));
  byId("forms").append(form);
  return form;
}
const titles = new Map(tools.map(tool=>[buildForm(tool),tool.result]));
const bill = byId("bill-split");
const recipe = byId("recipe-scaler");
const pin = byId("pin");
const note = byId("pin-note");
const choices = new Map();
let lastResult;
const ingredients = byId("ingredients");
const notice = byId("notice");
const result = byId("result");
const copy = byId("copy");
let current = bill;
let revision = 0;
const saveStorage = () => globalThis.idSaveStorage ?? localStorage;
const key = () => "id.everyday.v1." + current.id;

function addItem(amount = "", label = "") {
  const row = byId("ingredient").content.firstElementChild.cloneNode(true);
  const [quantity, name] = row.querySelectorAll("input");
  quantity.value = amount;
  name.value = label;
  row.querySelector("button").onclick = () => {
    row.remove();
    updateRows();
    invalidate();
    remember();
    byId("add").focus();
  };
  ingredients.append(row);
  updateRows();
  return quantity;
}

function updateRows() {
  for (const button of ingredients.querySelectorAll("button")) button.disabled = ingredients.childElementCount <= 1;
  byId("add").disabled = ingredients.childElementCount >= 32;
}

function formData() {
  const data = { version: 1, app: current.id, ...Object.fromEntries(new FormData(current)) };
  if (current === recipe) {
    data.items = Array.from(ingredients.children, row => {
      const [quantity, name] = row.querySelectorAll("input");
      return { amount: quantity.value, label: name.value };
    });
  }
  return data;
}

function inputData() {
  return validate(formData());
}

function forgetResult() {
  copy.disabled = pin.disabled = true;
  lastResult = null;
  note.textContent = "";
}

function invalidate() {
  revision++;
  notice.textContent = "";
  result.textContent = "Choose " + current.querySelector(".primary").textContent + " to update.";
  forgetResult();
}

const modules = new Map();
async function moduleBytes(app) {
  if (modules.has(app)) return modules.get(app);
  const pending = (async()=>{
    if (typeof EMBEDDED_APPS !== "undefined") {
      const bytes = atob(EMBEDDED_APPS[app]);
      return Uint8Array.from(bytes,c=>c.charCodeAt(0));
    }
    const response = await fetch("./"+app+".wasm");
    if (!response.ok) throw new Error("App unavailable. Check your connection and retry.");
    return response.arrayBuffer();
  })();
  modules.set(app,pending);
  try { return await pending; }
  catch (error) {
    if (modules.get(app)===pending) modules.delete(app);
    throw error;
  }
}


async function run() {
  const ticket = ++revision;
  forgetResult();
  recalculatePins();
  result.textContent = "Calculating…";
  try {
    const data = inputData();
    const module = await WebWasmApp.instantiate(await moduleBytes(data.app));
    if (ticket !== revision) return;
    const lines = calculate(module, data);
    result.replaceChildren(...lines.map(line => {
      const div = document.createElement("div");
      div.textContent = line;
      return div;
    }));
    lastResult = {data,lines};
    copy.disabled = false;
    renderOptions();
  } catch (error) {
    if (ticket !== revision) return;
    if (error instanceof WebAssembly.CompileError || error instanceof WebAssembly.RuntimeError || error instanceof TypeError) {
      modules.delete(current.id);
      result.textContent = "Couldn’t run the app. Check your connection or sign in again, then retry.";
    } else result.textContent = error.message;
  }
}

function refreshSaved() {
  let saved = false;
  try {
    saved = saveStorage().getItem(key()) !== null;
  } catch { /* Downloads remain available if storage is disabled. */ }
  byId("load").disabled = byId("forget").disabled = !saved;
  byId("save").textContent = saved ? "Replace saved" : "Save here";
}

const autosaveKey = app => "id.everyday.workspace.v1."+app;
const sessions = new Map();
const defaults = new Map();
const state = () => sessions.get(current.id);
const pins = () => choices.get(current.id) || [];
const serialize = () => workspaceText(formData(),pins());

function describeStorage() {
  const s = state();
  const status = byId("storage-status");
  let message = s.previous === null
    ? "Local cache is on; syncs to Cloudflare when signed in to Launchpad."
    : "Inputs and pins cached locally; syncs when signed in to Launchpad.";
  if (s.error) message = s.error;
  if (s.conflict) message = "Saved inputs changed in another tab. Your changes are only in this tab.";
  if (s.damaged) message = "This saved workspace could not be opened. Download the original before resetting. New edits stay in this tab.";
  status.dataset.warning = String(!!(s.error || s.conflict || s.damaged));
  if (status.textContent !== message) status.textContent = message;
  byId("conflict").hidden = !s.conflict;
  byId("reset-workspace").disabled = !!s.conflict;
  byId("original").hidden = !s.damaged;
}
function unavailable() {
  state().error = "Local cache unavailable. Download a backup before leaving.";
  describeStorage();
}
function checkChange() {
  try {
    if (saveStorage().getItem(autosaveKey(current.id)) !== state().previous) {
      state().conflict = true;
      describeStorage();
      return false;
    }
  } catch {
    unavailable();
    return false;
  }
  return !state().conflict;
}
function remember() {
  const s = state();
  if (s.conflict || s.damaged || !checkChange()) return;
  try {
    const text = serialize();
    if (s.previous !== text) saveStorage().setItem(autosaveKey(current.id), text);
    s.previous = text;
    s.error = "";
    describeStorage();
  } catch { unavailable(); }
}

function fillForm(data) {
  for (const field of current.querySelectorAll("[name]")) field.value = data[field.name];
  if (current===recipe) {
    ingredients.replaceChildren();
    for (const item of data.items) addItem(item.amount, item.label);
  }
}

function restoreWorkspace() {
  const app = current.id;
  const session = {previous:null};
  sessions.set(app,session);
  try { session.previous = saveStorage().getItem(autosaveKey(app)); }
  catch { unavailable(); return; }
  if (session.previous===null) {
    fillForm(defaults.get(app));
    choices.delete(app);
  } else {
    try {
      const saved = readWorkspace(session.previous,app);
      fillForm(saved.draft);
      choices.set(app,saved.pins);
    } catch { session.damaged = true; }
  }
}

// Also restore pins when the current draft is incomplete. Each option
// runs on a clean guest and stale loads cannot populate another sheet.
const loading = new WeakSet();
async function recalculatePins() {
  const sheet = pins();
  const app = current.id;
  const missing = sheet.filter(item=>!item.lines);
  if (!missing.length || loading.has(sheet)) return;
  loading.add(sheet);
  try {
    const bytes = await moduleBytes(app);
    for (const item of missing) {
      if (sheet!==choices.get(app)) return;
      const guest = await WebWasmApp.instantiate(bytes);
      item.lines = calculate(guest,item.data);
    }
  } catch {
    for (const item of missing) if (!item.lines) item.failed = true;
  } finally {
    loading.delete(sheet);
  }
  if (current.id===app && sheet===pins()) renderOptions();
}


function select(app, data, options) {
  const target = byId(app);
  current = titles.has(target) ? target : bill;
  for (const form of titles.keys()) form.hidden = form !== current;
  byId("result-title").textContent = titles.get(current);
  for (const link of document.querySelectorAll("nav a")) {
    if (link.hash === "#" + current.id) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
  if (!state()) restoreWorkspace();
  else checkChange();
  if (data) {
    fillForm(data);
    if (options) choices.set(current.id,options);
    remember();
  }
  describeStorage();
  refreshSaved();
  invalidate();
  renderOptions();
  run();
}

function openInputs(data, message, options) {
  history.replaceState(null, "", "#" + data.app);
  select(data.app, data, options);
  notice.textContent = message;
  current.querySelector("input").focus();
}

for (const form of titles.keys()) {
  form.addEventListener("input", () => {
    invalidate();
    remember();
  });
  form.onsubmit = event => {
    event.preventDefault();
    run();
  };
}
byId("add").onclick = () => {
  invalidate();
  addItem().focus();
  remember();
};
copy.onclick = async () => {
  try {
    await navigator.clipboard.writeText(result.innerText);
    notice.textContent = "Result copied.";
  } catch {
    notice.textContent = "Select the result text and copy it manually.";
  }
};

function action(id, fn) {
  byId(id).onclick = () => {
    try {
      fn();
      refreshSaved();
    } catch (error) {
      notice.textContent = error instanceof DOMException
        ? "Browser storage is unavailable. Download a file instead." : error.message;
    }
  };
}
action("save", () => {
  const text = JSON.stringify(inputData());
  if (saveStorage().getItem(key()) !== null && !confirm("Replace this app’s saved version?")) return;
  saveStorage().setItem(key(), text);
  notice.textContent = "Cached locally; syncs to Cloudflare when signed in.";
});
action("load", () => openInputs(parseFile(saveStorage().getItem(key())), "Opened the saved version."));
action("forget", () => {
  if (!confirm("Forget the saved version? Your open inputs will stay here.")) return;
  saveStorage().removeItem(key());
  notice.textContent = "Saved version removed.";
});
function download(text,type,name) {
  const blob = new Blob([text],{type});
  const link = document.createElement("a");
  link.href = URL.createObjectURL(blob);
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 30000);
}

action("backup",()=>download(serialize(),"application/json",current.id+"-workspace.json"));
action("original",()=>download(state().previous,"application/json",current.id+"-original.json"));
action("latest",()=>{
  if (!confirm("Discard this tab’s inputs and pins and open the latest saved workspace?")) return;
  restoreWorkspace();
  select(current.id);
});
action("replace-workspace",()=>{
  const s = state();
  const latest = saveStorage().getItem(autosaveKey(current.id));
  if (!confirm("Replace the other tab’s saved inputs and pins with this tab’s work?")) return;
  s.previous = latest;
  s.conflict = s.damaged = false;
  remember();
});
action("reset-workspace",()=>{
  const s = state();
  if (s.conflict || !confirm("Reset inputs and remove all pins for this calculator? Your separate saved version will stay here.")) return;
  if (checkChange()) {
    saveStorage().removeItem(autosaveKey(current.id));
    restoreWorkspace();
  } else if (s.error && !s.conflict) {
    fillForm(defaults.get(current.id));
    choices.delete(current.id);
  } else return;
  select(current.id);
  current.querySelector("input").focus();
});

action("download", () => {
  download(JSON.stringify(inputData(), null, 2),"application/json",current.id+".json");
  notice.textContent = "Use Open file to load the downloaded inputs.";
});
byId("open").onclick = () => byId("file").click();
byId("file").onchange = async event => {
  const file = event.target.files[0];
  event.target.value = "";
  if (!file) return;
  try {
    if (file.size > maxWorkspaceBytes) throw new Error("Choose a backup up to 128 KB or an input file up to 16 KB.");
    const ticket = revision;
    const text = await file.text();
    if (ticket !== revision) throw new Error("Your inputs changed. Choose the file again.");
    let format;
    try { format = JSON.parse(text)?.format; } catch { /* parseFile explains invalid files. */ }
    const message = "Opened " + file.name + " (cached locally).";
    if (format === workspaceFormat) {
      const {draft, pins} = readWorkspace(text);
      const title = tools.find(tool=>tool.id===draft.app).title;
      if (confirm("Replace the inputs and pins in "+title+" with this backup?")) openInputs(draft, message, pins);
    } else openInputs(parseFile(text), message);
  } catch (error) { notice.textContent = error.message; }
};
// Each option is a successful calculation and the precise inputs that
// produced it. A restored pin remains usable while results recalculate.
function renderOptions() {
  const sheet = pins();
  const pinned = lastResult && sheet.some(item=>JSON.stringify(item.data)===JSON.stringify(lastResult.data));
  byId("export-options").disabled = sheet.some(item=>!item.lines);
  byId("comparison").hidden = !sheet.length;
  pin.disabled = !lastResult || sheet.length >= maxOptions || pinned;
  note.textContent = sheet.length >= maxOptions ? "Remove an option to pin another." :
    pinned ? "Pinned below. Change an input and calculate again." : "";
  byId("options").replaceChildren(...sheet.map(item=>{
    const card = element("article");
    const controls = element("div",null,"tools");
    const reopen = element("button","Use inputs");
    reopen.setAttribute("aria-label","Use inputs from "+item.label);
    reopen.onclick = ()=>openInputs(item.data,"Reopened "+item.label+".");
    const remove = element("button","Remove");
    remove.setAttribute("aria-label","Remove "+item.label);
    remove.onclick = ()=>{
      sheet.splice(sheet.indexOf(item),1);
      remember();
      renderOptions();
      if (!sheet.length) pin.focus();
    };
    controls.append(reopen,remove);
    const lines = item.lines || [item.failed ? "Couldn’t calculate. Use inputs to retry." : "Recalculating…"];
    card.append(element("small",item.label),element("p",summary(item)),element("strong",lines[0]));
    for (const line of lines.slice(1)) card.append(element("div",line));
    card.append(controls);
    return card;
  }));
}

pin.onclick = ()=>{
  if (!lastResult || pin.disabled) return;
  const sheet = pins();
  let n = 1;
  while (sheet.some(item=>item.label === "Option "+n)) n++;
  lastResult.label = "Option "+n;
  sheet.push(lastResult);
  choices.set(current.id,sheet);
  remember();
  renderOptions();
};
action("export-options",()=>{
  const id = current.id;
  download(csv(comparisonTable(id, choices.get(id) || [])),"text/csv;charset=utf-8",id+"-comparison.csv");
  notice.textContent = "Open the CSV in Table Workshop or a spreadsheet.";
});
addItem("1.5", "cups flour");
addItem("2", "eggs");
for (const form of titles.keys()) {
  current = form;
  defaults.set(form.id,formData());
}
window.addEventListener("hashchange", () => {
  if (location.hash !== "#activity") select(location.hash.slice(1));
});
window.addEventListener("storage", event=>{
  refreshSaved();
  const name = autosaveKey(current.id);
  if (event.key===null || event.key===(globalThis.idSaveStorage?.keyFor(name) ?? name)) checkChange();
});
select(location.hash.slice(1));
