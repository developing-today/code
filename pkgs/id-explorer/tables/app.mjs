import { csv, csvIssue, json, maxBytes, parse, select } from "./table.mjs";

const $ = id => document.getElementById(id);
const pageSize = 25;
const sample = [
  "Item,Location,Quantity,Unit",
  '"Lentils, red",Pantry,2,bags',
  "Rice,Pantry,1,bag",
  "Limes,Fridge,3,pieces",
  '"Lentils, red",Pantry,2,bags',
  "Crème fraîche,Fridge,1,tub",
  "Spinach,Freezer,2,boxes",
].join("\n");
const label = (n, noun) => n + " " + noun + (n === 1 ? "" : "s");
let source, draft, table, result, page = 0, revision = 0;

// Store the original text once with the view controls. Imported files
// never enter this record without an explicit save for that specific file.
const saveStorage = () => globalThis.idSaveStorage ?? localStorage;
const storageKey = "id.tables.workspace.v1";
if (globalThis.idSaveStorage) {
  document.querySelector(".intro").textContent =
    "Pasted text and filters autosave locally with private cloud backup on by default. Files stay in this tab until you choose to save them.";
  $("keep-file").textContent = "Save entire file";
}
const storageLimit = 256 * 1024;
const utf8 = new TextEncoder();
let previous = null, blocked = false;
function status(message, warning = false) {
  $("storage").textContent = message;
  $("storage").dataset.warning = String(warning);
  $("resume").hidden = !blocked && (!previous || (!draft && source?.keep));
  $("keep-file").hidden = !!draft || !source || !!source.keep || source.template || blocked;
}
function unavailable() {
  status("Browser storage unavailable. Copy your text or download your results before leaving.", true);
}
function unchanged() {
  if (blocked) return false;
  try {
    if (saveStorage().getItem(storageKey) === previous) return true;
    blocked = true;
    status("The saved workspace changed in another tab. This tab’s changes are unsaved.", true);
  } catch { unavailable(); }
  return false;
}
function settings() {
  const delimiter = $("separator").value;
  return {headings:$("headings").checked,separator:delimiter === "tab" ? "\t" : delimiter};
}
function remember() {
  if (!unchanged()) return;
  const editing = !!draft;
  const input = editing ? {...draft,...settings()} : source;
  if (!input?.keep) {
    status(input?.template ? "Template only. Your saved table stays separate." :
      input ? "File in this tab only. Its name, contents and filters are unsaved." :
      "Autosave is available for workspaces up to 256 KiB.");
    return;
  }
  const text = editing && input.paste ? $("text").value : input.text;
  const tooLarge = () => status("Workspace exceeds 256 KiB. Your last save is unchanged. Copy the text or download results.",true);
  if (text.length > storageLimit) return tooLarge();
  const view = editing ? null : {
    find:$("find").value, dedup:$("dedup").checked, page,
    columns:boxes().map(box=>box.checked),
  };
  const next = JSON.stringify({
    version:1,name:input.name,text,paste:!!input.paste,headings:input.headings,separator:input.separator,view,
  });
  if (utf8.encode(next).length > storageLimit) return tooLarge();
  try {
    if (previous !== next) saveStorage().setItem(storageKey,next);
    previous = next;
    status(editing ? "Draft cached locally; syncs on Launchpad when signed in." : "Table and filters cached locally; syncs on Launchpad when signed in.");
  } catch { unavailable(); }
}
function restore() {
  let raw;
  try { raw = saveStorage().getItem(storageKey); }
  catch { unavailable(); return; }
  previous = raw;
  blocked = false;
  if (raw === null) {
    clearView();
    remember();
    return;
  }
  try {
    if (raw.length > storageLimit || utf8.encode(raw).length > storageLimit) throw new Error();
    const {version,name,text,paste,headings,separator,view} = JSON.parse(raw);
    if (version !== 1 || typeof name !== "string" || typeof text !== "string" ||
        typeof paste !== "boolean" || typeof headings !== "boolean" ||
        !["auto",",",";","\t"].includes(separator)) throw new Error();
    const input = {name,text,paste,headings,separator,keep:true};
    if (view === null) {
      clearView();
      beforeEdit = null;
      show(input);
    } else {
      if (typeof view.find !== "string" || view.find.length > 256 || typeof view.dedup !== "boolean" ||
          !Number.isSafeInteger(view.page) || view.page < 0 || !Array.isArray(view.columns) ||
          !view.columns.every(v=>typeof v === "boolean")) throw new Error();
      load(input,view);
    }
    status(view ? "Table and filters restored from local cache." : "Draft restored from local cache.");
  } catch {
    blocked = true;
    status("Cannot open this saved workspace. Reset it to enable autosave. New edits stay in this tab.",true);
  }
}

function show(pending) {
  revision++;
  draft = pending;
  $("error").textContent = "";
  $("apply").disabled = false;
  $("importer").hidden = !draft;
  $("workshop").hidden = !!draft || !table;
  $("empty").hidden = !!draft || !!table;
  $("text").value = "";
  if (!draft) return;
  $("source").textContent = draft.name;
  $("headings").checked = draft.headings ?? true;
  $("separator").value = draft.separator === "\t" ? "tab" : draft.separator ?? "auto";
  $("paste-label").hidden = !draft.paste;
  if (draft.paste) $("text").value = draft.text ?? "";
  $(draft.paste ? "text" : "apply").focus();
}

function load(input,view) {
  const parsed = parse(input.text, input);
  if (view && view.columns.length !== parsed.headers.length) throw new Error();
  table = parsed;
  source = input;
  show(null);
  $("name").textContent = input.name;
  const format = {",":"Comma", ";":"Semicolon", "\t":"Tab"}[table.separator];
  $("size").textContent = label(table.rows.length, "row") + " · " + label(table.headers.length, "column") + " · " + format;
  $("find").value = view?.find ?? "";
  $("dedup").checked = view?.dedup ?? false;
  $("chooser").open = false;
  $("columns").replaceChildren(...table.headers.map((header,i) => {
    const box = document.createElement("input");
    box.type = "checkbox";
    box.checked = view?.columns[i] ?? true;
    const title = document.createElement("label");
    title.className = "check";
    title.append(box, header);
    return title;
  }));
  filter();
  if (view) {
    page = Math.min(view.page,Math.max(0,Math.ceil(result.rows.length/pageSize)-1));
    draw();
  } else remember();
}

$("open").onclick = () => $("file").click();
$("file").onchange = () => {
  const file = $("file").files[0];
  $("file").value = "";
  if (file) {
    show({file,name:file.name});
    remember();
  }
};
let beforeEdit;
function edit(input) {
  beforeEdit = previous;
  show(input);
  $("keep-file").hidden = true;
}
$("paste").onclick = () => edit({name:"Pasted data",paste:true,keep:true});
$("sample").onclick = () => load({text:sample,name:"Pantry stock",template:true});
$("options").onclick = () => edit(source);
$("cancel").onclick = () => {
  const undo = draft.keep && previous !== beforeEdit;
  show(null);
  if (undo && unchanged()) {
    try {
      if (beforeEdit === null) saveStorage().removeItem(storageKey);
      else saveStorage().setItem(storageKey,beforeEdit);
      previous = beforeEdit;
    } catch { unavailable(); return; }
  }
  if (!source && previous && !blocked) restore();
  else remember();
};
$("keep-file").onclick = () => {
  if (!source || !unchanged() || !confirm(globalThis.idSaveStorage
    ? "Save the entire file, including hidden columns? This replaces your saved workspace and syncs privately when backup is on."
    : "Cache this entire file, including hidden columns, locally? This replaces any previous workspace; syncs privately when opened on Launchpad while signed in.")) return;
  source.keep = true;
  remember();
};
$("resume").onclick = () => {
  if (confirm("Close this table and open the latest saved workspace?")) restore();
};
$("clear").onclick = () => {
  if (!confirm(globalThis.idSaveStorage
    ? "Remove your saved table, draft and filters and clear this tab? Removal syncs when backup is on."
    : "Remove this browser’s saved table, draft and filters and clear this tab?")) return;
  try {
    if (saveStorage().getItem(storageKey) !== previous) { unchanged(); return; }
    saveStorage().removeItem(storageKey);
    blocked = false;
    previous = null;
  } catch { clearView(); unavailable(); return; }
  clearView();
  remember();
};
function clearView() {
  source = table = result = null;
  show(null);
  $("find").value = "";
  for (const id of ["name", "source", "size", "columns", "summary", "range", "csv-note"]) $(id).replaceChildren();
  for (const tag of ["thead", "tbody"]) document.querySelector(tag).replaceChildren();
  $("open").focus();
}

$("apply").onclick = async () => {
  const ticket = ++revision;
  const {file, name, paste, keep, template} = draft;
  const {headings,separator} = settings();
  $("error").textContent = "";
  $("apply").disabled = true;
  try {
    let text = paste ? $("text").value : draft.text;
    if (file) {
      if (file.size > maxBytes) throw new Error("Choose a file up to 2 MiB.");
      const bytes = await file.arrayBuffer();
      if (ticket !== revision) return;
      try { text = new TextDecoder("utf-8",{fatal:true}).decode(bytes); }
      catch { throw new Error("This file is not UTF-8. Export a UTF-8 CSV and try again."); }
    }
    load({ text, name, paste, headings, separator, keep, template });
    $("find").focus({preventScroll:true});
  } catch (error) {
    if (ticket !== revision) return;
    $("error").textContent = error.message || "Could not open this file.";
    $("apply").disabled = false;
  }
};

function boxes() {
  return [...$("columns").querySelectorAll("input")];
}
function filter() {
  const columns = boxes().flatMap((box, i) => box.checked ? [i] : []);
  result = select(table, columns, $("find").value, $("dedup").checked);
  $("selection").textContent = "Choose columns · " + columns.length + " of " + table.headers.length;
  const n = result.rows.length;
  $("summary").textContent = !columns.length ? "Choose at least one column." :
    !n ? "No matches. Try a different search." :
    label(n, "row") + " to download" + (result.duplicates ? " · " + label(result.duplicates, "duplicate") + " removed" : "");
  const issue = n ? csvIssue(result) : "";
  $("csv-note").textContent = issue;
  $("csv-note").hidden = !issue;
  $("csv").disabled = !n || !!issue;
  $("json").disabled = !n;
  $("scroll").hidden = !n;
  page = 0;
  draw();
}

function draw() {
  const {headers, rows} = result;
  const start = page * pageSize;
  const end = Math.min(start + pageSize, rows.length);
  $("clipped").hidden = true;
  function line(values, tag) {
    const tr = document.createElement("tr");
    for (const value of values) {
      const cell = document.createElement(tag);
      if (tag === "th") cell.scope = "col";
      if (value.length > 180) {
        cell.textContent = Array.from(value).slice(0, 180).join("") + "…";
        $("clipped").hidden = false;
      } else cell.textContent = value;
      tr.append(cell);
    }
    return tr;
  }
  document.querySelector("thead").replaceChildren(line(headers, "th"));
  document.querySelector("tbody").replaceChildren(...rows.slice(start, end).map(row => line(row, "td")));
  $("pages").hidden = rows.length <= pageSize;
  $("previous").disabled = !page;
  $("next").disabled = end >= rows.length;
  $("range").textContent = (start + 1) + "–" + end + " of " + rows.length;
  $("scroll").scrollTo(0,0);
}
$("find").oninput = $("dedup").onchange = $("columns").onchange = () => {
  filter();
  remember();
};
for (const id of ["all","none"]) $(id).onclick = () => {
  for (const box of boxes()) box.checked = id === "all";
  filter();
  remember();
};
$("previous").onclick = () => { page--; draw(); remember(); };
$("next").onclick = () => { page++; draw(); remember(); };

function download(text, type, extension) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([text], {type}));
  a.download = "table." + extension;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 15000);
}
$("csv").onclick = () => download(csv(result), "text/csv;charset=utf-8", "csv");
$("json").onclick = () => download(json(result), "application/json", "json");
$("text").oninput = $("separator").onchange = $("headings").onchange = remember;
window.addEventListener("storage", event=>{
  if (event.key === null || event.key === (globalThis.idSaveStorage?.keyFor(storageKey) ?? storageKey)) unchanged();
});
restore();
