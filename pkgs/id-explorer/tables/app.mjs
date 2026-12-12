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

function load(input) {
  const parsed = parse(input.text, input);
  table = parsed;
  source = input;
  show(null);
  $("name").textContent = input.name;
  const format = {",":"Comma", ";":"Semicolon", "\t":"Tab"}[table.separator];
  $("size").textContent = label(table.rows.length, "row") + " · " + label(table.headers.length, "column") + " · " + format;
  $("find").value = "";
  $("dedup").checked = false;
  $("chooser").open = false;
  $("columns").replaceChildren(...table.headers.map(header => {
    const box = document.createElement("input");
    box.type = "checkbox";
    box.checked = true;
    const title = document.createElement("label");
    title.className = "check";
    title.append(box, header);
    return title;
  }));
  filter();
}

$("open").onclick = () => $("file").click();
$("file").onchange = () => {
  const file = $("file").files[0];
  $("file").value = "";
  if (file) show({ file, name:file.name });
};
$("paste").onclick = () => show({name:"Pasted data", paste:true});
$("sample").onclick = () => load({text:sample, name:"Example · Pantry stock"});
$("options").onclick = () => show(source);
$("cancel").onclick = () => show(null);
$("clear").onclick = () => {
  source = table = result = null;
  show(null);
  $("find").value = "";
  for (const id of ["name", "source", "size", "columns", "summary", "range", "csv-note"]) $(id).replaceChildren();
  for (const tag of ["thead", "tbody"]) document.querySelector(tag).replaceChildren();
  $("open").focus();
};

$("apply").onclick = async () => {
  const ticket = ++revision;
  const {file, name, paste} = draft;
  const headings = $("headings").checked;
  const delimiter = $("separator").value;
  const separator = delimiter === "tab" ? "\t" : delimiter;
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
    load({ text, name, paste, headings, separator });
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
$("find").oninput = $("dedup").onchange = $("columns").onchange = filter;
for (const id of ["all","none"]) $(id).onclick = () => {
  for (const box of boxes()) box.checked = id === "all";
  filter();
};
$("previous").onclick = () => { page--; draw(); };
$("next").onclick = () => { page++; draw(); };

function download(text, type, extension) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([text], {type}));
  a.download = "table." + extension;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 15000);
}
$("csv").onclick = () => download(csv(result), "text/csv;charset=utf-8", "csv");
$("json").onclick = () => download(json(result), "application/json", "json");
$("sample").click();
