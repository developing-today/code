// NB1 is the Roc guest's own restore format. Keep unrun source separate from guest output.
// Never execute imported outputs or feed file contents into the command line.
import {mountLibrary} from "./notebook-library.mjs";
import {attachAutoHints} from "./auto-hints.mjs";
import {attachLinkPreviews} from "./link-preview.mjs";

// Only the bundled Android page can receive this narrow, per-page file port.
// No URL or file path is sent across it. The system picker owns the destination.
const androidPage="https://appassets.androidplatform.net/try/player/?app=notebook&offline=1";
let port, requestId=0, pendingFile;
if (typeof window!=="undefined" && window.top===window && location.href===androidPage) {
  window.addEventListener("message",event=>{
    if (port || event.data!=="id.notebook.files/v1" || event.ports?.length!==1 ||
        (event.source!==null && event.source!==window) ||
        (event.origin && event.origin!=="null" && event.origin!==location.origin)) return;
    port=event.ports[0];
    port.onmessage=({data})=>{
      let value;
      try { value=JSON.parse(data); } catch { return; }
      if (!pendingFile || value?.id!==pendingFile.id) return;
      const {resolve,reject,timer}=pendingFile;
      clearTimeout(timer);
      pendingFile=null;
      if (value.status==="ok" || value.status==="cancelled") resolve(value);
      else reject(Error(typeof value.error==="string" && value.error || "The device could not complete this file operation."));
    };
    document.body.dataset.notebookFiles="ready";
  });
}
function pick(options) {
  return new Promise((resolve,reject)=>{
    if (!port || pendingFile) return reject(Error("The file picker is unavailable."));
    const id=++requestId;
    const timer=setTimeout(()=>{
      pendingFile=null;
      reject(Error("The file picker timed out. Try again."));
    },180000);
    pendingFile={id,resolve,reject,timer};
    try { port.postMessage(JSON.stringify({id,...options})); }
    catch(error) { clearTimeout(timer); pendingFile=null; reject(error); }
  });
}
export function filename(title) {
  return title.normalize("NFC").replace(/[\\/:*?"<>|\x00-\x1f\x7f\u202a-\u202e\u2066-\u2069]/g,"-")
    .replace(/^\.+|[. ]+$/g,"").trim() || "Notebook";
}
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

// Compact source never carries output. Check the size after normalization too,
// before accepting an import that could not be saved or exported again.
export function sourceNotebook(draft) {
  const text=writeNotebook(draft,true);
  if (bytes(text)>limit) throw Error("The source with cell IDs and metadata exceeds 256 KB.");
  return text;
}

export function writeNotebook(records, sourceOnly=false) {
  const cells = records.cells.map(({id,cell_type,source,deps,execution_count,outputs}) => ({
    id, cell_type, source, metadata:{id_roclet:{deps}},
    ...(cell_type === "code" ? {execution_count:sourceOnly ? null : execution_count ?? null, outputs:sourceOnly ? [] : outputs ?? []} : {}),
  }));
  return JSON.stringify({nbformat:4, nbformat_minor:5, metadata:{mode:records.mode}, cells}, null, sourceOnly ? 0 : 2);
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

export function notebookEditor(surface, {current, instantiate, replace, showDraft, changed, onOpen, scope}) {
  let draft, result, pending = false, busy = false, revision = 0;
  const root = node("fieldset", undefined, "nb-editor");
  const tools = node("div", undefined, "row nb-tools");
  const mode = node("select");
  mode.setAttribute("aria-label","Run order");
  mode.add(new Option("Dependencies","roclet"));
  mode.add(new Option("Cell order","ipynb"));
  const notice = node("p");
  notice.setAttribute("role","status");
  const list = node("div");
  const run = button("Run all", () => apply());
  run.className = "primary";
  const file = node("input");
  file.type = "file";
  file.accept = ".ipynb,application/json";
  file.hidden = true;
  // Android checks the same flag before navigating. In a regular browser
  // request a leave warning only while an edit still needs saving.
  function warnBeforeClose(event) {
    if (!surface.dataset.unsaved) return;
    event.preventDefault();
    event.returnValue=true;
  }
  function markUnsaved() {
    revision++;
    surface.dataset.unsaved="true";
    if (location.href!==androidPage) window.addEventListener("beforeunload",warnBeforeClose);
  }
  function markSaved() {
    delete surface.dataset.unsaved;
    window.removeEventListener("beforeunload",warnBeforeClose);
  }
  const library=mountLibrary({
    scope,
    capture:()=>sourceNotebook(draft), read:readNotebook, open:editDocument,
    canReplace:()=>canReplace(),busy:()=>busy,
    unsaved:markUnsaved, saved:markSaved,
  });

  function dirty() {
    markUnsaved();
    if (!pending) showDraft?.();
    pending = true;
    library.dirty();
    root.classList.add("nb-pending");
    notice.textContent = "Draft · Run all to update results.";
    changed?.();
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
      if (!code) {
        const refPreview = node("div", undefined, "nb-ref-preview");
        const syncRefPreview = () => {
          refPreview.replaceChildren();
          const text = String(cell.source || "");
          const tokenRe = /\[\[([^\[\]\r\n]+)\]\]|@ref\(([^)\r\n]+)\)/g;
          let m;
          const seen = new Set();
          while ((m = tokenRe.exec(text)) !== null) {
            const raw = m[0];
            const inner = (m[1] || m[2] || "").trim();
            if (!inner || seen.has(raw)) continue;
            seen.add(raw);
            const chip = node("span", raw, "id-ref-token");
            chip.dataset.linkRef = raw;
            chip.tabIndex = 0;
            refPreview.append(chip);
          }
          refPreview.hidden = refPreview.childElementCount === 0;
        };
        syncRefPreview();
        const prevOnInput = edit.oninput;
        edit.oninput = () => {
          prevOnInput();
          syncRefPreview();
        };
        section.append(refPreview);
      }
      attachAutoHints(edit, {
        fetchHints: () =>
          draft.cells.map((c) => ({
            ref: `cell:${c.id}`,
            label: c.cell_type === "code" ? `Code · ${c.id}` : `Text · ${c.id}`,
            source: "graph",
            detail: "notebook",
          })),
        useGraphClient: true,
        onSelect: () => {
          cell.source = edit.value;
          dirty();
        },
      });
      const calculated = result?.cells.find(c => c.id === id);
      for (const out of calculated?.outputs || []) {
        const failed = out.output_type === "error";
        const value = failed ? out.ename + " · " + out.evalue : out.data?.["text/plain"];
        section.append(node("output",String(value ?? ""), failed ? "nb-error" : ""));
      }
      attachLinkPreviews(section, {
        localRecords: {
          cells: draft.cells.map((c) => ({
            id: c.id,
            title: `${c.cell_type === "code" ? "Code" : "Text"} · ${c.id}`,
            content: c.source,
          })),
        },
      });
      list.append(section);
      if (focus === id) edit.focus();
    }
  }
  function refresh(keepFile=false) {
    if (!keepFile) { library.reset(); markSaved(); }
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
      refresh(true);
      changed?.();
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
  async function importFile(selected) {
    if ((!selected && !port) || busy) return;
    root.disabled = busy = true;
    try {
      let text, name="";
      if (port) {
        const chosen=await pick({action:"open"});
        if (chosen.status==="cancelled") { notice.textContent="Open cancelled."; return; }
        text=chosen.text;
      } else {
        if (selected.size > limit) throw Error("Choose a file up to 256 KB.");
        text=new TextDecoder("utf-8",{fatal:true}).decode(await selected.arrayBuffer());
        name=selected.name.replace(/\.ipynb$/i,"").slice(0,80);
      }
      if (typeof text!=="string") throw Error("The selected file could not be read.");
      const imported=readNotebook(text);
      sourceNotebook(imported);
      if (!canReplace()) return;
      library.reset(name);
      editDocument(imported);
    } catch (err) { notice.textContent = "Could not open. " + err.message; }
    finally { root.disabled = busy = false; }
  }
  function editDocument(source) {
    onOpen?.();
    draft=source;
    result={steps:result.steps,cells:[]};
    dirty();
    draw();
    notice.textContent="Source only · Review these cells before running. File outputs and attachments were ignored.";
  }
  file.onchange=()=>{
    const selected=file.files[0];
    file.value="";
    importFile(selected);
  };
  async function download(format,sourceOnly=false) {
    if (busy || (!sourceOnly && pending && !await apply())) return;
    root.disabled = busy = true;
    try {
      let text;
      if (format==="ipynb") {
        text=sourceOnly ? sourceNotebook(draft) : writeNotebook(result);
        if (bytes(text)>limit) throw Error("This file exceeds 256 KB. Export source or shorten the notebook.");
      } else {
        const copy = await instantiate();
        const snapshot=current().snapshot();
        copy.restore(snapshot);
        if (copy.snapshot()!==snapshot) throw Error("Could not verify the current notebook.");
        copy.update(1,"export " + format);
        text = copy.records().last_reply;
        if (!text || text.startsWith("ERR")) throw Error("Export failed.");
      }
      const name=filename(library.name());
      if (port) {
        const stem=name.replace(/[^\p{L}\p{N} _-]/gu,"-").replace(/^[ _-]+/u,"").trim() || "Notebook";
        const reply=await pick({action:"save",format,text,name:stem});
        notice.textContent=reply.status==="ok" ? "Export saved in app storage." : "Save cancelled.";
        return;
      }
      const link = node("a");
      link.href = URL.createObjectURL(new Blob([text],{type:"application/octet-stream"}));
      link.download = name+"." + format;
      link.click();
      setTimeout(() => URL.revokeObjectURL(link.href),30000);
      notice.textContent = "Download requested. Keep a browser save for later edits.";
    } catch (err) { notice.textContent = "Could not export. "+err.message; }
    finally { root.disabled = busy = false; }
  }
  tools.append(run,mode,button("+ Code",()=>add("code")),button("+ Text",()=>add("markdown")));
  const files = node("div",undefined,"row nb-files");
  const start = node("div",undefined,"row nb-files nb-start");
  start.append(button("New notebook",()=>{
    if (!canReplace()) return;
    library.reset();
    draft = {mode:"roclet",cells:[]};
    dirty();
    draw();
  }),button("Open .ipynb",()=>port ? importFile() : file.click()));
  files.append(file,button("Download .ipynb",()=>download("ipynb")),
    button("Export source",()=>download("ipynb",true)),button("HTML",()=>download("html")),button("Roc",()=>download("roc")));
  root.append(start,tools,notice,list,files);
  surface.addEventListener("keydown",event=>{
    if (event.key?.toLowerCase()==="s" && (event.ctrlKey || event.metaKey) &&
        !event.altKey && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      if (!busy && !event.repeat) library.save();
    }
  });
  surface.classList.add("nb-surface");
  surface.replaceChildren(library.root,root);
  refresh();
  return {
    refresh, canReplace,
    source:()=>pending ? writeNotebook(draft,true) : undefined,
    reopen(source) {
      draft=source;
      result={steps:result.steps,cells:[]};
      markUnsaved();
      showDraft?.();
      pending=true;
      root.classList.add("nb-pending");
      notice.textContent="Recovered draft · Review cells before running.";
      draw();
    },
    pending:()=>pending,
    discard() { library.reset(); markSaved(); },
    revision:()=>revision,
    busy:()=>busy,
    prepare:async()=>!busy && (!pending || await apply()),
    saved:()=>{ if (!pending && (!library.name() || !library.editing())) markSaved(); },
  };
}
