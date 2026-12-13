// NB1 is the Roc guest's own restore format. The host stores pending source separately from results.
// Never execute imported outputs or feed file contents into the command line.
const limit = 256 * 1024;
const bytes = text => new TextEncoder().encode(text).length;
const validId = id => typeof id === "string" && /^[a-zA-Z0-9_-]{1,64}$/.test(id);
function nextId(cells) {
  const used = new Set(cells.map(c => c.id));
  let n = 1;
  while (used.has("cell_" + n)) n++;
  return "cell_" + n;
}

export function readNotebook(text, max=limit) {
  if (bytes(text) > max) throw Error("Choose a file up to 256 KB.");
  let data;
  try { data = JSON.parse(text); } catch {}
  if (data?.nbformat !== 4 || !Array.isArray(data.cells) || data.cells.length > 128)
    throw Error("Choose a Jupyter v4 notebook with up to 128 cells.");
  const cells = [];
  const used = new Set(data.cells.map(c => c?.id).filter(id => id !== undefined));
  for (const row of data.cells) {
    const id = row?.id === undefined ? nextId([...used].map(id => ({id}))) : row.id;
    if (!validId(id) || cells.some(c => c.id === id))
      throw Error("Each cell needs a distinct valid ID.");
    used.add(id);
    if (!["code","markdown"].includes(row?.cell_type))
      throw Error("Only code and Markdown cells can be opened.");
    const raw = row.source;
    const source = Array.isArray(raw) && raw.every(s => typeof s === "string") ? raw.join("") : raw;
    const deps = row.metadata?.id_roclet?.deps ?? [];
    if (typeof source !== "string" || !Array.isArray(deps) || !deps.every(validId) ||
        deps.length > 128 || new Set(deps).size !== deps.length)
      throw Error("Check the source and dependencies in cell " + id + ".");
    cells.push({id, cell_type:row.cell_type, source, deps});
  }
  return {mode:data.metadata?.mode === "roclet" ? "roclet" : "ipynb", cells};
}

export function writeNotebook(records) {
  const cells = records.cells.map(({id,cell_type,source,deps,execution_count,outputs}) => ({
    id, cell_type, source, metadata:{id_roclet:{deps}},
    ...(cell_type === "code" ? {execution_count, outputs} : {}),
  }));
  return JSON.stringify({nbformat:4, nbformat_minor:5, metadata:{mode:records.mode}, cells}, null, 2);
}

// Only commit an exact restore. The guest can return its sample on invalid input.
export async function evaluateDraft(draft, steps, instantiate) {
  const snapshot = JSON.stringify({v:"NB1", ...draft, steps:steps + 1,
    last_reply:"RUN", stdio_lines:["RUN"]});
  if (bytes(snapshot) > limit) throw Error("Reduce this notebook to 256 KB before running.");
  const candidate = await instantiate();
  candidate.restore(snapshot);
  const recovered = JSON.parse(candidate.snapshot());
  if (recovered.v !== "NB1" || recovered.steps !== steps + 1 || recovered.mode !== draft.mode ||
      JSON.stringify(recovered.cells) !== JSON.stringify(draft.cells) || !candidate.view())
    throw Error("Could not reopen these exact cells. Your draft is still here.");
  return candidate;
}

function node(tag, text, name) {
  const el = document.createElement(tag);
  if (text !== undefined) el.textContent = text;
  if (name) el.className = name;
  return el;
}
function button(label, click, name) {
  const el = node("button", label);
  el.type = "button";
  if (name) el.setAttribute("aria-label",name);
  el.onclick = click;
  return el;
}

export function notebookEditor(surface, {current, instantiate, replace, changed}) {
  let draft, result, pending = false, busy = false, revision = 0;
  const root = node("fieldset", undefined, "nb-editor");
  const tools = node("div", undefined, "row nb-tools");
  const mode = node("select");
  mode.setAttribute("aria-label","Run order");
  mode.add(new Option("Dependency order","roclet"));
  mode.add(new Option("Document order","ipynb"));
  const notice = node("p");
  notice.setAttribute("role","status");
  const list = node("div");
  const run = button("Run all", () => apply());
  run.className = "primary";
  const file = node("input");
  file.type = "file";
  file.accept = ".ipynb,application/json";
  file.hidden = true;

  function dirty() {
    revision++;
    surface.dataset.unsaved = "true";
    pending = true;
    root.classList.add("nb-pending");
    notice.textContent = "Draft · Run all to update results.";
    changed();
  }
  function draw(focus) {
    mode.value = draft.mode;
    list.replaceChildren();
    if (!draft.cells.length) list.append(node("p","Add a code cell for a calculation or a text cell for notes."));
    for (const [i,cell] of draft.cells.entries()) {
      const {id,cell_type} = cell;
      const code = cell_type === "code";
      const section = node("section", undefined, "nb-cell");
      const bar = node("div", undefined, "row");
      const label = node("label",(code ? "Code" : "Text") + " · " + id);
      const edit = node("textarea");
      label.htmlFor = edit.id = "nb-" + i;
      edit.value = cell.source;
      edit.rows = Math.min(12,Math.max(2,cell.source.split("\n").length));
      edit.spellcheck = !code;
      edit.autocapitalize = code ? "off" : "sentences";
      edit.oninput = () => { cell.source = edit.value; dirty(); };
      const move = delta => {
        draft.cells.splice(i,1);
        draft.cells.splice(i + delta,0,cell);
        dirty();
        draw(id);
      };
      const up = button("↑", () => move(-1), "Move " + id + " up");
      const down = button("↓", () => move(1), "Move " + id + " down");
      up.disabled = i === 0;
      down.disabled = i === draft.cells.length - 1;
      bar.append(label,up,down,button("Remove", () => {
        if (cell.source && !confirm("Remove cell " + id + "?")) return;
        draft.cells.splice(i,1);
        for (const other of draft.cells) other.deps = other.deps.filter(d => d !== id);
        dirty();
        draw(draft.cells[Math.max(0,i-1)]?.id);
      }, "Remove " + id));
      section.append(bar,edit);
      const calculated = result?.cells.find(c => c.id === id);
      for (const out of calculated?.outputs || []) {
        const failed = out.output_type === "error";
        const value = failed ? out.ename + " · " + out.evalue : out.data?.["text/plain"];
        section.append(node("output",String(value ?? ""), failed ? "nb-error" : ""));
      }
      list.append(section);
      if (focus === id) edit.focus();
    }
  }
  function refresh() {
    const saved = JSON.parse(current().snapshot());
    draft = {mode:saved.mode,cells:saved.cells};
    result = current().records();
    pending = false;
    root.classList.remove("nb-pending");
    notice.textContent = result.cycle_detected ? "Circular dependencies · " + result.cycle_nodes.join(", ") :
      "Run order · " + (result.execution_order.join(" → ") || "No code cells");
    draw();
  }
  async function apply() {
    if (busy) return false;
    root.disabled = busy = true;
    try {
      const candidate = await evaluateDraft(draft,result.steps,instantiate);
      replace(candidate);
      revision++;
      refresh();
      changed();
      return true;
    } catch (error) {
      notice.textContent = "Unable to run. " + error.message;
      return false;
    } finally { root.disabled = busy = false; }
  }
  function add(type) {
    if (draft.cells.length >= 128) {
      notice.textContent = "This editor supports up to 128 cells.";
      return;
    }
    const id = nextId(draft.cells);
    draft.cells.push({id,cell_type:type,source:"",deps:[]});
    dirty();
    draw(id);
  }
  mode.onchange = () => { draft.mode = mode.value; dirty(); };
  root.onkeydown = e => {
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && !e.isComposing) {
      e.preventDefault();
      apply();
    }
  };
  const canReplace = () => !surface.dataset.unsaved || confirm("Replace the open notebook and lose its unsaved edits?");
  file.onchange = async () => {
    const selected = file.files[0];
    file.value = "";
    if (!selected || busy) return;
    root.disabled = busy = true;
    try {
      if (selected.size > limit) throw Error("Choose a file up to 256 KB.");
      const imported = readNotebook(new TextDecoder("utf-8",{fatal:true}).decode(await selected.arrayBuffer()));
      if (!canReplace()) return;
      draft = imported;
      result = {steps:result.steps,cells:[]};
      dirty();
      draw();
      notice.textContent = "Source only · Review these cells before running. File outputs and attachments were ignored.";
    } catch (err) { notice.textContent = "Could not open. " + err.message; }
    finally { root.disabled = busy = false; }
  };
  async function download(format) {
    if (pending && !await apply()) return;
    root.disabled = busy = true;
    try {
      let text;
      if (format === "ipynb") text = writeNotebook(result);
      else {
        const copy = await instantiate();
        copy.restore(current().snapshot());
        copy.update(1,"export " + format);
        text = copy.records().last_reply;
        if (!text || text.startsWith("ERR")) throw Error("Export failed.");
      }
      const link = node("a");
      link.href = URL.createObjectURL(new Blob([text],{type:"application/octet-stream"}));
      link.download = "Notebook." + format;
      link.click();
      setTimeout(() => URL.revokeObjectURL(link.href),30000);
      notice.textContent = "Download requested. Keep a browser save for later edits.";
    } catch { notice.textContent = "Could not export. The open notebook is unchanged."; }
    finally { root.disabled = busy = false; }
  }
  tools.append(run,mode,button("+ Code",()=>add("code")),button("+ Text",()=>add("markdown")));
  const files = node("div",undefined,"row nb-files");
  files.append(button("New notebook",()=>{
    if (!canReplace()) return;
    draft = {mode:"roclet",cells:[]};
    dirty();
    draw();
  }),button("Open .ipynb",()=>file.click()),file,button("Download .ipynb",()=>download("ipynb")),
    button("HTML",()=>download("html")),button("Roc",()=>download("roc")));
  root.append(tools,notice,list,files);
  surface.classList.add("nb-surface");
  surface.replaceChildren(root);
  refresh();
  return {
    refresh, canReplace,
    source:()=>pending ? writeNotebook(draft) : undefined,
    reopen(source) {
      draft=source;
      result={steps:result.steps,cells:[]};
      revision++;
      surface.dataset.unsaved="true";
      pending=true;
      root.classList.add("nb-pending");
      notice.textContent="Recovered draft · Review cells before running.";
      draw();
    },
    revision:()=>revision,
    busy:()=>busy,
    prepare:async()=>!busy && (!pending || await apply()),
    saved:()=>{ if (!pending) delete surface.dataset.unsaved; },
  };
}
