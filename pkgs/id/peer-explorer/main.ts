import sample from "../hosted-worker/test/fixtures/hosted-export-sets.json" with { type: "json" };
import {
  compare,
  inspect,
  MAX_BYTES,
  MAX_CHANGES,
  readView,
  saveView,
  transfer,
  type Location,
  type Snapshot,
} from "./view.ts";

const get = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const kind = get<HTMLSelectElement>("kind");
const author = get<HTMLSelectElement>("author");
const eventId = get<HTMLSelectElement>("event-id");
const locationFilter = get<HTMLSelectElement>("location");
const send = get<HTMLButtonElement>("transfer");
const progress = get("progress");
const notice = get("notice");
const results = get("results");
const controls = get<HTMLFieldSetElement>("controls");
let a: Snapshot | null = null;
let b: Snapshot | null = null;
let prefix: string[] = [];
let source = "";
let sourceA = "";

function download(bytes: Uint8Array, name: string) {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([new Uint8Array(bytes)], { type: "application/octet-stream" }));
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 30000);
}

const labels = new Map([
  ["document.put", "File saved"],
  ["document.remove", "File removed"],
  ["message", "Message"],
  ["chat.message.v1", "Chat message"],
  ["note.create", "Note created"],
  ["note.revise", "Note edited"],
]);

// Keep imported paths intact even when a copy has no matching events.
function options(
  select: HTMLSelectElement,
  title: string,
  values: Set<string>,
  selected: string | undefined,
  label: (value: string) => string,
) {
  select.replaceChildren(new Option(title, ""));
  for (const value of values) select.add(new Option(label(value), value));
  if (selected !== undefined && !values.has(selected)) select.add(new Option("No match in these copies", selected));
  select.value = selected ?? "";
}

function render() {
  progress.textContent = "";
  notice.textContent = source;
  results.replaceChildren();
  get<HTMLInputElement>("second").disabled = !a;
  get("comparison").hidden = !a;
  if (!a) {
    send.onclick = null;
    for (const name of ["summary", "counts", "included"]) get(name).textContent = "";
    for (const select of [kind, author, eventId]) select.replaceChildren();
    return;
  }
  const all = compare(a, b, []);
  const rows = compare(a, b, prefix, locationFilter.value as Location);
  locationFilter.hidden = !b;
  options(kind, "All changes", new Set(all.map((row) => row.kind)), prefix[0], (name) => labels.get(name) ?? name);
  const byKind = all.filter((row) => row.kind === prefix[0]);
  author.hidden = !prefix.length;
  options(
    author,
    "All signing keys",
    new Set(byKind.map((row) => row.author)),
    prefix[1],
    (key) => "Key " + key.slice(0, 12),
  );
  eventId.hidden = prefix.length < 2;
  options(
    eventId,
    "All changes by this key",
    new Set(byKind.filter((row) => row.author === prefix[1]).map((row) => row.id)),
    prefix[2],
    (id) => "Change " + id.slice(0, 12),
  );

  send.disabled = !rows.length || rows.length > MAX_CHANGES;
  const attachments = new Set(rows.map((row) => row.fileHash).filter(Boolean)).size;
  get("included").textContent =
    rows.length > MAX_CHANGES
      ? "Choose at most 2,000 changes."
      : !rows.length
        ? "Nothing to transfer. Try a different filter."
        : "Includes the changes shown below and " + attachments + (attachments === 1 ? " file." : " files.");
  send.onclick = async () => {
    controls.disabled = true;
    progress.textContent = "Checking the selected changes…";
    try {
      const bytes = await transfer(rows);
      download(bytes, "id-changes.json");
      progress.textContent = "Open the downloaded JSON as copy B on the other device.";
    } catch (error) {
      progress.textContent = error instanceof Error ? error.message : "Could not prepare the download.";
    } finally {
      controls.disabled = false;
    }
  };
  get("summary").textContent = rows.length + (rows.length === 1 ? " change" : " changes");
  get("counts").textContent = b
    ? ["Both", "A only", "B only"]
        .map((label) => label + " · " + rows.filter((r) => r.location === label).length)
        .join("    /    ")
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
  sourceA = "";
  locationFilter.value = "All";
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
    locationFilter.value = "All";
    sourceA = "A · Sample";
    source =
      "Sample · Copy B has one more signed change than copy A. Choose “Missing from A” to download just that change.";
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
    void load(
      async () => {
        if (file.size > (filter ? 1024 : MAX_BYTES)) throw Error("File too large");
        if (filter) {
          prefix = readView(new Uint8Array(await file.arrayBuffer()));
          return;
        }
        const snapshot = await inspect(JSON.parse(await file.text()));
        locationFilter.value = "All";
        if (id === "first") {
          a = snapshot;
          b = null;
          sourceA = "A · " + file.name;
          source = sourceA;
        } else {
          b = snapshot;
          source = sourceA + "   /   B · " + file.name;
        }
        prefix = [];
      },
      filter
        ? "Choose an ID event filter without a time limit."
        : "Could not verify this file. Choose an intact, small bridge export.",
    );
  };
}

get("sample").onclick = () => {
  void demo();
};
get("reset").onclick = clear;
kind.onchange = () => {
  prefix = kind.selectedIndex ? [kind.value] : [];
  render();
};
author.onchange = () => {
  prefix = author.selectedIndex ? [kind.value, author.value] : [kind.value];
  render();
};
eventId.onchange = () => {
  prefix = eventId.selectedIndex ? [kind.value, author.value, eventId.value] : [kind.value, author.value];
  render();
};
locationFilter.onchange = render;
get("save-view").onclick = () => download(saveView(prefix), "id-view.cbor");
clear();
void demo();
