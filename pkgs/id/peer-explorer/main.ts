import sample from "../hosted-worker/test/fixtures/hosted-export-sets.json" with { type: "json" };
import { compare, inspect, MAX_BYTES, readView, saveView, type Snapshot } from "./view.ts";

const get = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const kind = get<HTMLSelectElement>("kind");
const notice = get("notice");
const results = get("results");
const controls = get<HTMLFieldSetElement>("controls");
let a: Snapshot | null = null;
let b: Snapshot | null = null;
let prefix: string[] = [];
let source = "";

function download(bytes: Uint8Array, name: string) {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([new Uint8Array(bytes)], { type: "application/octet-stream" }));
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 30000);
}

const labels = new Map([
  ["document.put", "File saved"], ["document.remove", "File removed"],
  ["message", "Message"], ["chat.message.v1", "Chat message"],
  ["note.create", "Note created"], ["note.revise", "Note edited"],
]);

function render() {
  notice.textContent = source;
  results.replaceChildren();
  get<HTMLInputElement>("second").disabled = !a;
  get("comparison").hidden = !a;
  if (!a) return;
  const all = compare(a, b, []);
  const rows = compare(a, b, prefix);
  kind.replaceChildren(new Option("All changes", ""));
  for (const name of new Set(all.map(row => row.kind))) {
    kind.add(new Option(labels.get(name) ?? name, name));
  }
  if (prefix.length > 1 || (prefix.length && !all.some(row => row.kind === prefix[0]))) {
    kind.add(new Option("Imported view", "imported"));
    kind.selectedIndex = kind.options.length - 1;
  } else {
    kind.value = prefix[0] ?? "";
  }
  get("summary").textContent = rows.length + (rows.length === 1 ? " change" : " changes");
  get("counts").textContent = b
    ? ["Both", "A only", "B only"].map(label => label + " · " + rows.filter(r => r.location === label).length).join("    /    ")
    : "Only copy A is open.";
  for (const row of rows) {
    const li = document.createElement("li");
    const location = document.createElement("span");
    location.textContent = row.location;
    if (row.location !== "Both") location.className = "unique";
    const text = document.createElement("div");
    const title = document.createElement("strong");
    title.textContent = labels.get(row.kind) ?? row.kind;
    const detail = document.createElement("small");
    detail.textContent = "Key " + row.author.slice(0, 8) + " · Change " + row.id.slice(0, 12);
    text.append(title, detail);
    li.append(location, text);
    const file = row.file;
    if (file) {
      const button = document.createElement("button");
      button.textContent = "Save file";
      button.onclick = () => download(file, "id-" + row.id + ".bin");
      li.append(button);
    }
    results.append(li);
  }
}

function clear() {
  a = b = null;
  prefix = [];
  source = "Open a backup or try the sample.";
  render();
}

async function load(task: () => Promise<void>, failure: string) {
  controls.disabled = true;
  notice.textContent = "Checking this copy…";
  try {
    await task();
    render();
  } catch {
    notice.textContent = failure + (a ? " The previous view is unchanged. " + source : "");
  } finally {
    controls.disabled = false;
  }
}

function demo() {
  return load(async () => {
    const snapshot = await inspect(sample);
    const entries = [...snapshot].sort((x, y) => x[1].seq - y[1].seq);
    a = new Map(entries.slice(0, 3));
    b = snapshot;
    source = "Sample · Copy B has one more signed change than copy A. Look for the orange label.";
    prefix = [];
  }, "Could not check the sample. Try a current browser with Ed25519 support on HTTPS.");
}

for (const id of ["first", "second", "open-view"]) {
  const input = get<HTMLInputElement>(id);
  input.onchange = () => {
    const file = input.files?.[0];
    input.value = "";
    if (!file) return;
    const filter = id === "open-view";
    void load(async () => {
      if (file.size > (filter ? 1024 : MAX_BYTES)) throw Error("File too large");
      if (filter) {
        prefix = readView(new Uint8Array(await file.arrayBuffer()));
        return;
      }
      const snapshot = await inspect(JSON.parse(await file.text()));
      if (id === "first") {
        a = snapshot;
        b = null;
        source = "A · " + file.name;
      } else {
        b = snapshot;
        source = sourceA + "   /   B · " + file.name;
      }
      if (id === "first") sourceA = source;
      prefix = [];
    }, filter ? "Choose an ID event filter without a time limit." :
      "Could not verify this file. Choose an intact, small bridge export.");
  };
}

let sourceA = "A · Sample";
get("sample").onclick = () => { sourceA = "A · Sample"; void demo(); };
get("reset").onclick = () => { sourceA = ""; clear(); };
kind.onchange = () => { prefix = kind.value ? [kind.value] : []; render(); };
get("save-view").onclick = () => download(saveView(prefix), "id-view.cbor");
clear();
void demo();
