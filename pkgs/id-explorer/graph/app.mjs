import { MAX_PACK, descriptor, digest, merge, pack, unpack } from "./pack.mjs";
import { discussionURL } from "../community/discussion.mjs";
import { hasOverride } from "../community/target.mjs";
import { publicHost, loadPack, publishPack } from "./remote.mjs";

const $ = id => document.getElementById(id);
const blank = () => ({ objects: new Map(), blobs: new Map() });
const utf8 = new TextEncoder();
let state = blank();
let selected;
let busy = false;
let dirty = false;
// Local IDs stay private even when a public collection is in the same tab.
const published = new Set();

function status(message, error = false) {
  $("status").textContent = message;
  $("status").dataset.state = error ? "error" : "ok";
}

async function action(fn) {
  if (busy) return;
  busy = true;
  try {
    await fn();
  } catch (error) {
    status(error.message || "Could not complete that action.", true);
  } finally {
    busy = false;
  }
}

function el(tag, text) {
  const item = document.createElement(tag);
  item.textContent = text;
  return item;
}

function short(text, max = 18) {
  const chars = Array.from(text);
  return chars.length > max ? chars.slice(0, max - 1).join("") + "…" : text;
}

function title(obj) {
  if (obj.kind === "file") return obj.label;
  if (obj.kind === "property") return obj.key + " = " + short(JSON.stringify(obj.value), 36);
  return (obj.undirected ? "Shared link · " : "Link · ") + obj.relation;
}

function available(obj) {
  return obj.kind === "file" && state.blobs.has(obj.hash);
}

function missing() {
  const keys = new Set();
  for (const obj of state.objects.values()) {
    if (obj.kind === "file" && !available(obj)) keys.add(obj.hash);
  }
  return [...keys].sort();
}

function add(delta, obj) {
  const id = descriptor(obj);
  delta.objects.set(id, obj);
  return id;
}

function file(delta, label, data, format = "text") {
  const hash = digest(data);
  delta.blobs.set(hash, data);
  return add(delta, { kind:"file", hash, size:data.byteLength, label, sources:[], format });
}

function commit(delta, focus, message) {
  state = merge(state, delta);
  $("permalink").hidden = true;
  selected = focus || selected || state.objects.keys().next().value;
  dirty = true;
  $("filter").value = "";
  render();
  status(message);
}

function choose(id) {
  selected = id;
  render();
}

function selectButton(id, heading, detail) {
  const row = el("button", heading);
  row.append(el("small", detail));
  row.setAttribute("aria-pressed", String(id === selected));
  row.onclick = () => choose(id);
  return row;
}

function inventory() {
  const term = $("filter").value.trim().toLowerCase();
  const list = $("list");
  list.replaceChildren();
  for (const [id, obj] of state.objects) {
    if (term && ![id, obj.label, obj.hash, obj.note, obj.relation, obj.key, obj.value?.toString(), ...(obj.sources || [])]
      .some(s => s?.toLowerCase().includes(term))) continue;
    const tag = obj.kind === "property" ? "Property" : obj.kind === "link" ? "Link" :
      available(obj) ? "On hand" : "Reference";
    list.append(selectButton(id, title(obj), tag + " · " + id.slice(-8)));
  }
  if (!list.childElementCount) list.append(el("p", term ? "No matches." : "No objects yet."));
}

function svg(tag, attrs, text) {
  const item = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [key, value] of Object.entries(attrs)) item.setAttribute(key, value);
  if (text !== undefined) item.textContent = text;
  return item;
}

// Up to six unique neighbors. The list below retains every edge and direction.
function map(links, properties) {
  const view = $("view");
  view.replaceChildren();
  const neighbors = new Map();
  const obj = state.objects.get(selected);
  if (obj.kind === "link") {
    neighbors.set(obj.from, obj.undirected ? "end" : "from");
    neighbors.set(obj.to, obj.undirected ? "end" : "to");
  } else if (obj.kind === "property") {
    neighbors.set(obj.subject, "describes");
  }
  for (const [, edge] of links) {
    if (edge.from === selected) neighbors.set(edge.to, (edge.undirected ? "↔ " : "→ ") + edge.relation);
    if (edge.to === selected) neighbors.set(edge.from, (edge.undirected ? "↔ " : "← ") + edge.relation);
  }
  for (const [id] of properties) if (!neighbors.has(id)) neighbors.set(id, "property");
  neighbors.delete(selected);
  const positions = [[437,150],[83,150],[397,45],[123,255],[123,45],[397,255]];
  function tile(id, x, y) {
    const item = state.objects.get(id);
    const group = svg("g", { role:"button", tabindex:0, "aria-label": title(item) });
    const fill = id === selected ? "#ffd698" : item.kind === "link" ? "#dbd7ff" :
      item.kind === "property" ? "#b8d9fa" : "#c6eed7";
    group.append(svg("rect", { x:x-75, y:y-24, width:150, height:48, rx:15, fill }),
      svg("text", { x, y:y+5, fill:"#133932" }, short(title(item), 14)));
    group.addEventListener("click", () => choose(id));
    group.addEventListener("keydown", event => {
      if (["Enter"," "].includes(event.key)) { event.preventDefault(); choose(id); }
    });
    view.append(group);
  }
  const nearby = [...neighbors].slice(0, positions.length);
  nearby.forEach(([id, verb], i) => {
    const [x,y] = positions[i];
    const labelY = i < 2 ? y - 35 : (y + 150) / 2 + 3;
    view.append(svg("line", { x1:260, y1:150, x2:x, y2:y, stroke:"#8dbba6", "stroke-width":2 }),
      svg("text", { x:i < 2 ? x : (x+260)/2, y:labelY, class:"verb" }, short(verb, 15)));
    tile(id,x,y);
  });
  tile(selected,260,150);
  if (!nearby.length) view.append(svg("text", { x:260, y:214, class:"verb" }, "No neighbors yet"));
}

function inspect(obj, links, properties) {
  map(links, properties);
  $("name").textContent = title(obj);
  $("get").hidden = !available(obj);
  $("subject").hidden = obj.kind !== "property";
  if (obj.kind === "property") {
    $("subject").textContent = "View subject · " + title(state.objects.get(obj.subject));
    $("subject").onclick = () => choose(obj.subject);
  }
  $("info").textContent = obj.kind === "property" ? JSON.stringify(obj.value) :
    obj.kind === "link" ? obj.note || "No annotation" :
    obj.size.toLocaleString() + " bytes · " + (available(obj) ? "Content verified" : "Reference only") +
    (obj.format === "record" ? " · Use the CLI to verify signatures" : "");
  $("preview").hidden = true;
  $("preview").textContent = "";
  if (available(obj) && ["text", "json"].includes(obj.format)) {
    const data = state.blobs.get(obj.hash);
    $("preview").textContent = new TextDecoder().decode(data.subarray(0, 2000)) +
      (data.length > 2000 ? "…" : "");
    $("preview").hidden = false;
  }
  const ids = $("ids");
  ids.replaceChildren("Object ID", el("code", selected));
  if (publicEnabled() && published.has(selected)) {
    const discuss = el("a","Discuss this object ↗");
    discuss.href = discussionURL(selected);
    discuss.target = "_blank";
    discuss.rel = "noopener noreferrer";
    ids.append(discuss);
  }
  if (obj.hash) ids.append("Content ID", el("code", obj.hash));
  for (const source of obj.sources || []) ids.append("Source", el("code", source));
  $("properties").replaceChildren();
  for (const [id, property] of properties) {
    const type = typeof property.value === "number" ? "integer" : typeof property.value;
    $("properties").append(selectButton(id, title(property), type + " · " + id.slice(-8)));
  }
  if ($("attach").dataset.subject !== selected) {
    resetProperty();
    $("attach").dataset.subject = selected;
  }
  $("target").textContent = "On " + title(obj) + " · " + selected.slice(-8);
}

function render() {
  inventory();
  const links = [...state.objects].filter(([,obj]) => obj.kind === "link");
  const properties = [...state.objects].filter(([,obj]) => obj.kind === "property");
  const fileCount = state.objects.size - links.length - properties.length;
  $("counts").textContent = fileCount + " files · " + links.length + " links · " + properties.length + " properties";
  $("v2").hidden = !properties.length && !links.some(([, edge]) => edge.undirected);
  const count = missing().length;
  $("missing").textContent = count + " missing";
  $("request").disabled = !count;
  $("refs").disabled = !selected;
  $("full").disabled = !selected || count > 0;
  $("link").disabled = !selected;
  $("publishRefs").disabled = !selected;
  $("publishFull").disabled = !selected || count > 0;
  $("empty").hidden = Boolean(selected);
  $("view").toggleAttribute("hidden", !selected);
  $("inspector").hidden = !selected;
  if (selected) inspect(state.objects.get(selected), links, properties.filter(([, p]) => p.subject === selected));
  const previous = $("to").value;
  for (const select of [$("from"), $("to")]) {
    select.replaceChildren();
    for (const [id, obj] of state.objects) {
      select.add(new Option(short(title(obj), 32) + " · " + id.slice(-6), id));
    }
  }
  if (selected) {
    $("from").value = selected;
    $("to").value = previous && previous !== selected ? previous :
      [...state.objects.keys()].find(id => id !== selected) || selected;
  }
  const relations = $("relations");
  relations.replaceChildren();
  for (const [id, edge] of links) {
    const from = title(state.objects.get(edge.from));
    const to = title(state.objects.get(edge.to));
    const mark = edge.undirected ? " ↔ " : " → ";
    relations.append(selectButton(id, from + mark + edge.relation + mark + to, edge.note));
  }
  if (!links.length) relations.append(el("p","Choose two objects and describe how they connect."));
}

function download(data, name) {
  const a = document.createElement("a");
  const url = URL.createObjectURL(new Blob([data], {type:"application/octet-stream"}));
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 60000);
}

function input(id, accept) {
  $(id).onchange = event => {
    const files = [...event.target.files];
    event.target.value = "";
    if (!files.length) return;
    action(async () => {
      if (files.length > 1000 || files.reduce((sum,f) => sum + f.size,0) > MAX_PACK)
        throw new Error("Choose at most 1,000 files and 16 MiB at a time.");
      await accept(files);
    });
  };
}

input("open", async ([source]) => {
  const delta = unpack(new Uint8Array(await source.arrayBuffer()));
  commit(delta, null, "Pack verified and merged. Existing files are preserved.");
});

input("files", async files => {
  const delta = blank();
  const wanted = new Set(missing());
  for (const source of files) {
    const bytes = new Uint8Array(await source.arrayBuffer());
    const hash = digest(bytes);
    if (wanted.has(hash)) {
      delta.blobs.set(hash, bytes);
      wanted.delete(hash);
    } else {
      const format = /\.json$/i.test(source.name) ? "json" :
        source.type.startsWith("text/") || /\.(txt|md)$/i.test(source.name) ? "text" : "bytes";
      file(delta, source.name, bytes, format);
    }
  }
  commit(delta, null, "Files added. Each matching reference now has its content.");
});

$("filter").oninput = inventory;
$("compose").onsubmit = event => {
  event.preventDefault();
  action(() => {
    const delta = blank();
    const id = file(delta, $("title").value, utf8.encode($("text").value));
    commit(delta, id, "Note added. Include files when sharing the note text.");
    $("compose").reset();
    $("new").open = false;
  });
};
$("connect").onsubmit = event => {
  event.preventDefault();
  action(() => {
    const delta = blank();
    const edge = { kind:"link", from:$("from").value, to:$("to").value,
      relation:$("relation").value.trim(), note:$("note").value.trim() };
    const origin = edge.from;
    if ($("direction").value === "undirected") {
      edge.undirected = true;
      if (edge.from > edge.to) [edge.from, edge.to] = [edge.to, edge.from];
    }
    add(delta, edge);
    commit(delta, origin, "Link saved in this tab. Export a pack to keep it.");
    $("note").value = "";
  });
};
function valueType() {
  const type = $("type").value;
  $("choice").hidden = type !== "boolean";
  $("literal").hidden = type === "boolean";
  $("value").placeholder = type === "integer" ? "Whole number" : "Text, including spaces";
}

function resetProperty() {
  $("attach").reset();
  $("editing").open = false;
  valueType();
}

$("type").onchange = valueType;
$("attach").onsubmit = event => {
  event.preventDefault();
  action(() => {
    const delta = blank();
    let value = $("value").value;
    if ($("type").value === "boolean") value = $("boolean").value === "true";
    if ($("type").value === "integer") {
      if (!/^-?(0|[1-9][0-9]*)$/.test(value) || !Number.isSafeInteger(Number(value)))
        throw new Error("Enter an integer between −9007199254740991 and 9007199254740991.");
      value = Number(value);
    }
    const id = add(delta, { kind:"property", subject:selected, key:$("key").value, value });
    if (state.objects.has(id)) {
      status("This property already exists. Select it to add a link or a property of its own.");
      return;
    }
    commit(delta, selected, "Property saved. Both types of pack include this value.");
    resetProperty();
  });
};
$("sample").onclick = () => action(() => {
  const delta = blank();
  const fileId = (name, text) => file(delta, name, utf8.encode(text));
  const sighting = fileId("Heron sighting", "A great blue heron landed on a fallen log at the bend in the river.");
  const trail = fileId("River trail", "North fork · 2.3 miles. Check the water level before setting out.");
  const photos = fileId("Photo list", "Frame 12 · heron on log\nFrame 14 · river bend");
  add(delta, {kind:"link", from:sighting, relation:"seen-on", to:trail, note:"Near the footbridge"});
  add(delta, {kind:"link", from:photos, relation:"documents", to:sighting, note:"See frame 12"});
  commit(delta, sighting, "Sample loaded. Select a neighbor to explore it.");
});
$("get").onclick = () => {
  const obj = state.objects.get(selected);
  if (available(obj)) download(state.blobs.get(obj.hash), "id-" + obj.hash.slice(-12) + ".bin");
};
$("request").onclick = () => download(JSON.stringify(missing()), "wanted.json");
for (const id of ["full","refs"]) $(id).onclick = () => action(() => {
  const full = id === "full";
  download(pack(state, full), full ? "collection.idpack" : "references.idpack");
  if (full || !state.blobs.size) dirty = false;
  status(full ? "Complete pack prepared." : "Reference pack prepared. Original file bytes are excluded.");
});
function publicEnabled() {
  const url = new URL(location.href);
  return publicHost(url) && !hasOverride(url.searchParams);
}

// Storage mode and account status are independent. Opening a local graph
// must never send its title, IDs, file contents or URL to the profile API.
if (document.body.hasAttribute("data-people") && !hasOverride(new URL(location.href).searchParams)) {
  const statusBar=el("div","");
  statusBar.className="graph-account";
  document.querySelector("header").after(statusBar);
  let epoch=0;
  async function account() {
    const request=++epoch;
    const action=el("a","App account");
    action.href="/try/store/?account=1";
    action.target="_blank";
    action.rel="noopener noreferrer";
    statusBar.replaceChildren(el("span","Checking sign-in…"),action);
    try {
      const res=await fetch("/try/player/profile",{cache:"no-store",referrerPolicy:"no-referrer"});
      if (!res.ok) throw Error();
      const {id}=await res.json();
      if (request!==epoch) return;
      if (id===null) {
        action.textContent="Sign in";
        statusBar.replaceChildren(el("span","Signed out"),action);
      } else if (/^u-[a-f0-9]{64}$/.test(id)) {
        const {personBadge}=await import("../community/people.mjs");
        if (request!==epoch) return;
        action.textContent="Account";
        statusBar.replaceChildren(el("span","Signed in"),personBadge(id,id),action);
      } else throw Error();
    } catch {
      if(request!==epoch)return;
      const retry=el("button","Check again");
      retry.onclick=account;
      statusBar.replaceChildren(el("span","Sign-in unavailable"),retry,action);
    }
  }
  account();
  document.addEventListener("visibilitychange",()=>{if(!document.hidden)account();});
  window.addEventListener("pageshow",e=>{if(e.persisted)account();});
}

if (publicEnabled()) {
  $("public").hidden = false;
  const shared = new URL(location.href).searchParams.get("pack");
  if (shared) {
    $("root").value = shared;
    $("public").open = true;
  }
  $("retrieve").onsubmit = event => {
    event.preventDefault();
    action(async () => {
      if (!publicEnabled()) return;
      status("Fetching and verifying the collection…");
      const delta = await loadPack($("root").value.trim(), $("hydrate").checked);
      for (const id of delta.objects.keys()) published.add(id);
      commit(delta, null, "Public collection verified and merged. Local changes stay in this tab.");
    });
  };
  for (const id of ["publishRefs", "publishFull"]) $(id).onclick = () => action(async () => {
    if (!publicEnabled()) return;
    const full = id === "publishFull";
    const warning = "Publish all " + state.objects.size +
      " objects publicly, including names, hashes, sources, property values, links and annotations? " +
      (full ? "This includes every file and note in full. " : "File bytes and note text are excluded. ") +
      "Anyone can keep a copy.";
    if (!window.confirm(warning)) return;
    $("permalink").hidden = true;
    status("Publishing the collection…");
    const root = await publishPack(state, full);
    for (const id of state.objects.keys()) published.add(id);
    render();
    const link = new URL("/try/graph/", location.origin);
    link.searchParams.set("pack", root);
    $("root").value = root;
    $("permalink").href = link.href;
    $("permalink").textContent = "Share this public collection · " + root;
    $("permalink").hidden = false;
    status(full ? "Complete collection published." : "References published. No file contents sent.");
  });
  $("public-search-form").onsubmit = event => {
    event.preventDefault();
    const queryText = $("public-search-input").value.trim();
    const box = $("public-search-results");
    if (!queryText) {
      box.replaceChildren();
      return;
    }
    action(async () => {
      if (!publicEnabled()) return;
      status("Searching public graph…");
      const res = await fetch("/try/graph/api?q=" + encodeURIComponent(queryText) + "&limit=12", {
        cache: "no-store", referrerPolicy: "no-referrer",
      });
      const data = await res.json();
      if (!res.ok) throw new Error(data.error || "Search failed.");
      box.replaceChildren();
      if (!data.items?.length) {
        box.append(el("p", "No public graph matches."));
        status("Search finished.");
        return;
      }
      for (const hit of data.items) {
        const card = el("div", null);
        const obj = hit.object || {};
        const heading = obj.kind === "pack" ? "Collection · " + (obj.label || hit.id.slice(-12)) :
          obj.label || obj.relation || obj.key || hit.id.slice(-12);
        const btn = selectButton(hit.id, heading, (hit.room ? "#" + hit.room + " · " : "") + (hit.text || obj.note || hit.id.slice(-12)));
        btn.onclick = () => {
          if (obj.kind === "pack") {
            $("root").value = hit.id;
            action(async () => {
              status("Fetching and verifying the collection…");
              const delta = await loadPack(hit.id, $("hydrate").checked);
              for (const oid of delta.objects.keys()) published.add(oid);
              commit(delta, null, "Public collection verified and merged.");
            });
          } else if (hit.room) {
            window.open(discussionURL(hit.room, hit.id, hit.room === "forum"), "_blank", "noopener,noreferrer");
          }
        };
        card.append(btn);
        box.append(card);
      }
      status(data.items.length + " public match" + (data.items.length === 1 ? "" : "es") + " found.");
    });
  };
}
window.addEventListener("beforeunload", event => {
  if (dirty) { event.preventDefault(); event.returnValue = true; }
});
render();
