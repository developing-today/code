import { withTarget } from "../community/target.mjs";
import { WebWasmApp } from "./runtime.mjs";
import { accountDialog, signOut } from "./account.mjs";
import { publishForm, putRelease } from "./publish.mjs";

const $ = selector => document.querySelector(selector);
function el(tag, content, cls) {
  const node = document.createElement(tag);
  if (content != null) node.textContent = content;
  if (cls) node.className = cls;
  return node;
}
function button(label, action, id, cls) {
  const b = el("button",label,cls);
  if (id) b.id = id;
  b.onclick = async () => {
    b.disabled = true;
    try { await action(); } catch (e) { report(e); }
    finally { b.disabled = false; }
  };
  return b;
}
function link(label, url) {
  const a = el("a",label);
  a.href = url.startsWith("?") ? withTarget(community ? url+"&community=1" : url) : url;
  a.target = "_blank";
  a.rel = "noopener noreferrer";
  return a;
}
function report(error) {
  const out = $("#modal").open ? $("#form-error") : $("#player").open ? $("#playing") : $("#notice");
  (out || $("#notice")).textContent = error.message;
}
const community = new URL(location.href).searchParams.get("community") === "1";
let accounts = false, hasCommunity = false;
async function api(command) {
  const res = await fetch(community ? "./api?community=1" : "./api", command ? {
    method:"POST", referrerPolicy:"same-origin", headers:{"content-type":"application/json"}, body:JSON.stringify(command),
    keepalive:command.op === "leave",
  } : {cache:"no-store"});
  if (!command) hasCommunity = res.headers.get("X-Launchpad-Curation") === "enabled";
  if (!command) accounts = res.headers.get("X-Launchpad-Accounts") === "passkeys";
  if (!res.ok) throw new Error((await res.json()).error || "Store unavailable");
  return command?.op === "download" ? res.blob() : res.json();
}
let app, data, visible, tab = "all", session;
let saved = new Set();
const key = () => "launchpad/" + data.actor.id;
const aliases = item => Object.keys(data.aliases).filter(k=>data.aliases[k] === item.id);
const short = id => id.startsWith("u-") ? id.slice(0,10) + "…" : id;
const selected = () => visible.find(x=>x.id === app.snapshot());
const send = command => app.update(1,command);

function artwork(item, small = false) {
  const art = el("div",null,"art " + (item.namespace === "id" ? item.id : "release"));
  if (item.namespace === "id" && item.id !== "flight") {
    const tone = Array.from(item.id).reduce((n,c)=>n*31+c.charCodeAt(0),0) % 8;
    art.classList.add("tone"+tone);
  }
  art.setAttribute("aria-hidden","true");
  if (item.image && !small && !item.hidden) {
    const image = el("img");
    image.alt = "";
    image.referrerPolicy = "no-referrer";
    image.loading = "lazy";
    image.src = item.image;
    image.onerror = () => image.remove();
    art.append(image);
  }
  if (item.id !== "flight") {
    const marks = {"bill-split":"÷","recipe-scaler":"½","savings-goal":"◎","unit-price":"¢",peers:"⇄","web-wasm":"{ }"};
    art.append(el("b",marks[item.id] || Array.from(item.title)[0]?.toUpperCase()));
    return art;
  }
  // A deterministic landscape with a curved flight path across the sun.
  const svg = (tag,attrs) => {
    const n = document.createElementNS("http://www.w3.org/2000/svg",tag);
    for (const [key,value] of Object.entries(attrs)) n.setAttribute(key,value);
    return n;
  };
  const view = svg("svg",{viewBox:small ? "340 0 320 320" : "0 0 900 320",preserveAspectRatio:"xMidYMid slice"});
  view.append(svg("circle",{cx:550,cy:148,r:104,fill:"#fff0af"}));
  for (const [fill,d] of [
    ["#ba7979","M0 160 120 122 260 189 402 144 540 216 690 174 900 214"],
    ["#645479","M0 184 170 232 278 195 422 241 625 197 830 105 900 125"],
    ["#313756","M0 179 170 212 290 253 482 265 710 230 900 168"],
    ["#182538","M0 209 260 287 590 308 900 220"]
  ]) view.append(svg("path",{fill,d:d+" V320 H0Z"}));
  for (let i=0;i<52;i++) {
    const x=102+((i*137)%700), y=130+Math.sin(x/115)*48+Math.cos(i*21)*37;
    view.append(svg("path",{fill:"#182233",d:"M-14 -5 Q-5 -6 0 -1 Q5 -8 15 -6 Q5 -4 0 3 Q-6 -3 -14 -5",
      transform:"translate("+x+" "+y+") rotate("+Math.sin(i)*28+") scale("+(0.25+(i%8)*0.11)+")"}));
  }
  art.append(view);
  return art;
}

// The directory always starts from the complete visible catalog. Filters in
// the detail pane must not strand a visitor in an empty tab on a phone.
const sections = new Map([
  ["Social", "irc phpbb instagram twitter lounge contacts poll"],
  ["Games", "asteroids backgammon basalt-borough battleship bellhop-peak bricks bridge burrow cairn cells checkers chess chip8 cistern-keep cloud-cobbler codenames colony connect-four crank-castle craps crest-tricks crown-crossing delta-works dockyard-dash drift-salvage emberhold farkle faultline fleet-five gilded-draw glass-orchard glimmer-otter go hearts honey-run lantern-boxes lantern-karts light-trails loomdeep mancala moon-wheel morris-mill night-ferryman orbit orchard-eights pacifism paddle-ball pairs-parlor paper-comet patience pebble-sow pig-picnic pinwheel-pier prism-quay pyramid-sun rain-diver reversi shutter-nine space-invaders spades summit-dice switchback territory tic-tac-toe tidal-abbey tide-lines trio-drop twin-banco velvet-twenty-one yacht"],
  ["Notes & work", "atlas-notes cal-personal cal-shared checklist decks jira lending meeting-planner mind-map notebook notes-wall notion obsidian sheets sketch sticky-didit study timers"],
  ["Files & graphs", "core-graph file-explorer graph graph-explorer peers"],
].flatMap(([label, names])=>names.split(" ").map(id=>[id,label])));
function category(x) {
  if (x.namespace !== "id") return "Community";
  if (x.kind === "platform") return "Platforms";
  return sections.get(x.id) || (x.id.endsWith("-viewer") ? "Viewers" : "Tools");
}
const keywords = new Map([
  ["unit-price","shopping store groceries bargain compare packs price per ounce"],
  ["savings-goal","budget money expenses savings planner"],
  ["peers","compare merge backups differences p2panda willow signed transfer"],
  ["irc","chat messaging messages channels rooms instant messenger"],
  ["phpbb","forum forums discussions bulletin board threads topics"],
  ["graph","connections graph sharing public collections"],
  ["sheets","spreadsheet formulas"], ["jira","tasks issues kanban"],
  ["instagram","photos pictures"], ["twitter","microblog feed"],
  ["cloud-cobbler","platformer puzzle bridge"],
  ["lantern-karts","racing go kart go-karts gokarts"],
  ["drift-salvage","arcade space"], ["switchback","arcade road"],
  ["cal-personal","calendar"], ["cal-shared","calendar"],
]);
function matches(x, query) {
  if (!query) return true;
  const extra = x.namespace === "id" ? keywords.get(x.id) : "";
  const index = [x.title,x.description,x.namespace,x.name,category(x),extra,
    ...x.required,...x.optional,...x.platforms,...aliases(x)].join(" ").toLowerCase();
  return query.split(/\s+/).every(word=>index.includes(word));
}
const directory = $("#directory");
const entries = () => data.listings.filter(x=>!x.hidden);
const categorySlug = label => label.toLowerCase().replace(/[^a-z0-9]+/g,"-");
// Share a filtered directory via the address bar. Keep the selected listing,
// community scope and all explicit destinations intact, including empty ones.
let addressTimer;
function directoryAddress() {
  const url = new URL(location.href);
  for (const key of ["apps","category","q"]) url.searchParams.delete(key);
  if (directory.open) {
    const group = $("#directory-category").value;
    const query = $("#directory-search").value.trim();
    url.searchParams.set("apps","1");
    if (group && group !== "copies") url.searchParams.set("category",categorySlug(group));
    if (query) url.searchParams.set("q",query);
  }
  if (url.href !== location.href) history.replaceState(null,"",url);
}
// Directory discovery looks at key names only. A copy stays in the
// current browser profile even when the visitor signs out of Launchpad.
function localCopies() {
  const copies = new Set();
  try {
    for (const key of Object.keys(localStorage)) {
      const match = /^(?:id\.everyday\.v1\.|id\.player-save\/v1\/)([a-z0-9-]+)$/.exec(key);
      if (match) copies.add(match[1]);
    }
  } catch { /* Storage is optional. */ }
  return copies;
}
function renderDirectory() {
  const query = $("#directory-search").value.trim().toLowerCase();
  const group = $("#directory-category").value;
  $("#game-gallery").hidden=group!=="Games";
  $("#game-gallery").href=withTarget("/try/player/?app=midway");
  $("#directory-reset").disabled = !group && !query;
  const copies = localCopies();
  const hasCopy = x=>x.namespace === "id" && copies.has(x.id);
  const rows = entries().filter(x=>(group === "copies" ? hasCopy(x) : !group || category(x) === group) && matches(x,query))
    .sort((a,b)=>a.title.localeCompare(b.title));
  const list = $("#directory-list");
  $("#directory-count").textContent = rows.length === 1 ? "1 result" : rows.length+" results";
  list.replaceChildren(...rows.map(x=>{
    // Only bundled, single-shard releases can start directly. All others
    // retain the regular details, shard chooser and external-site warning.
    const direct = x.namespace === "id" && x.shards === 1 && !!x.launch;
    const item = el("li");
    const row = button("",async ()=>{
      directory.close();
      tab = "all";
      $("#search").value = $("#platform").value = "";
      browse(x.id);
      if (direct) await launch(x,1);
      else $("#detail").scrollIntoView({block:"start"});
    });
    row.dataset.id = x.id;
    const label = el("span");
    label.append(el("strong",x.title),el("small",category(x)+" · "+(hasCopy(x) ? "Saved here" : short(x.namespace))));
    row.append(artwork(x,true),label,el("span",direct ? "Open" : "Details","directory-action"));
    item.append(row);
    return item;
  }));
  if (!rows.length) list.append(el("li","No matches. Try another category or a shorter search.","empty"));
  list.scrollTop = 0;
  clearTimeout(addressTimer);
  addressTimer = setTimeout(directoryAddress,180);
}
function openDirectory(slug = "", query = "") {
  const search = $("#directory-search");
  search.value = query.slice(0,search.maxLength);
  const options = [...new Set(entries().map(category))].sort();
  const copies = localCopies();
  const count = entries().filter(x=>x.namespace === "id" && copies.has(x.id)).length;
  $("#directory-category").replaceChildren(new Option("All categories",""),
    ...(count ? [new Option("Saved in this browser ("+count+")","copies")] : []),
    ...options.map(x=>new Option(x,x)));
  $("#directory-category").value = options.find(label=>categorySlug(label)===slug.toLowerCase()) || "";
  renderDirectory();
  directory.showModal();
  directoryAddress();
}
$("#all-apps").onclick = ()=>openDirectory();
$("#games").onclick = ()=>openDirectory("games");
$("#directory-reset").onclick = ()=>{
  $("#directory-search").value = "";
  $("#directory-category").value = "";
  renderDirectory();
  $("#directory-search").focus();
};
directory.onclose = ()=>{
  clearTimeout(addressTimer);
  directoryAddress();
};
$("#directory-search").oninput = $("#directory-category").onchange = renderDirectory;
$("#directory-close").onclick = ()=>directory.close();

function browse(prefer = app.snapshot()) {
  const query = $("#search").value.trim().toLowerCase();
  visible = data.listings.filter(x=>
    (tab === "all" || (tab === "featured" && x.featured) || (tab === "platform" && x.kind === "platform") ||
       (tab === "saved" && saved.has(x.id))) &&
    (!$("#platform").value || x.platforms.includes($("#platform").value)) &&
    matches(x,query)
  ).sort((a,b)=>Number(b.featured)-Number(a.featured));
  send("clear");
  for (const x of visible) send("add\t" + x.id + "\t" + x.title.replace(/[\t\r\n]/g," "));
  if (visible.some(x=>x.id === prefer)) send("select\t"+prefer);
  $("#all-apps").textContent = "All apps · "+entries().length;
  $("#all-apps").disabled = $("#games").disabled = false;
  $("#count").hidden = visible.length === entries().length;
  $("#count").textContent = visible.length + (visible.length === 1 ? " release" : " releases");
  $("#cards").replaceChildren(...visible.map(x=>{
    const b = button("",()=>choose("select\t"+x.id));
    b.dataset.id = x.id;
    const label = el("span");
    label.append(el("strong",x.title),el("small",short(x.namespace)+" / "+x.name));
    b.append(artwork(x,true), label);
    if (x.featured) b.append(el("span","★","star"));
    return b;
  }));
  for (const b of document.querySelectorAll("[data-tab]")) b.setAttribute("aria-pressed",String(tab === b.dataset.tab));
  $("#prev").disabled = $("#next").disabled = visible.length < 2;
  show();
}

function choose(command) {
  send(command);
  show();
  $("#cards [aria-current=true]")?.scrollIntoView({block:"nearest",inline:"nearest"});
}
function markdown(page) {
  const box = el("details");
  box.append(el("summary",page.title));
  for (const line of page.markdown.split("\n")) {
    const h = line.match(/^(#{1,3})\s+(.*)/);
    const row = el(h ? "h"+(h[1].length+2) : "p");
    for (const part of (h ? h[2] : line.replace(/^[-*] /,"• ")).split(/(\*\*[^*]+\*\*|\x60[^\x60]+\x60)/g)) {
      if (part.startsWith("**") && part.endsWith("**")) row.append(el("strong",part.slice(2,-2)));
      else if (part.startsWith("\x60") && part.endsWith("\x60")) row.append(el("code",part.slice(1,-1)));
      else row.append(part);
    }
    box.append(row);
  }
  return box;
}
function storageAvailable() {
  try { return !!window.localStorage; } catch { return false; }
}
function facts(rows,cls="facts") {
  const dl = el("dl",null,cls);
  for (const [name,value] of rows) {
    const cell = el("div");
    cell.append(el("dt",name),el("dd",value || (value === 0 ? "0" : "—")));
    dl.append(cell);
  }
  return dl;
}
const statRows = x=>[["Downloads",x.downloads],["Users",x.users],["Active now",x.active],["Peak active",x.peak],["Peak in one shard",x.shardPeak]];
function show() {
  const x = selected(), root = $("#detail");
  for (const b of $("#cards").children) b.setAttribute("aria-current",String(b.dataset.id === x?.id));
  root.replaceChildren();
  if (!x) {
    root.append(el("p",tab === "saved" && !saved.size ? "Save a release to see it here on this device." : "No releases match these filters.","empty"));
    return;
  }
  const url = new URL(location.href);
  url.search = new URLSearchParams({id:x.id});
  if (community) url.searchParams.set("community","1");
  if (!directory.open) history.replaceState(null,"",withTarget(url.href));
  const title = el("h1",x.title);
  title.id = "title";
  const body = el("div",null,"body");
  const meta = el("div",null,"tags");
  if (x.hidden) meta.append(el("b","Hidden by admin"));
  if (x.featured) meta.append(el("b","★ Featured"));
  for (const tag of [x.kind,...x.platforms,x.version]) meta.append(el("span",tag));
  body.append(meta,title,el("small",x.namespace+" / "+x.name,"path"),el("p",x.description,"desc"));
  const actions = el("div",null,"actions");
  const shard = el("input");
  shard.type = "number"; shard.min = shard.value = "1"; shard.max = String(x.shards);
  if (x.shards > 1) {
    const label = el("label","Shard of "+x.shards);
    label.append(shard);
    actions.append(label);
  }
  if (x.launch && !x.hidden) actions.append(button(x.namespace === "id" ? "▶  Launch" : "Open hosted app ↗",()=>launch(x,shard.valueAsNumber),"launch","primary"));
  if (x.filename && !x.hidden) actions.append(button(x.filename === "ID-Everyday.html" ? "↓ All four offline" : "↓ Download",
    ()=>download(x),"download",x.launch ? "" : "primary"));
  if (!x.launch && !data.actor.guest && !x.hidden) actions.append(button("Check in",()=>launch(x,shard.valueAsNumber),"launch"));
  actions.append(button(saved.has(x.id) ? "✓ Saved" : "+ Library",()=>{
    if (saved.has(x.id)) saved.delete(x.id); else saved.add(x.id);
    browse();
    try { localStorage.setItem(key(),JSON.stringify([...saved])); } catch { throw new Error("Saved for this tab only."); }
  }));
  body.append(actions);
  if (x.namespace !== "id") {
    body.append(el("small","Publisher upload · Check the file before running it." +
      (x.launch ? " Opens "+new URL(x.launch).host : " Check in while using the downloaded app.")));
  }
  if (x.video && !x.hidden) body.append(link("Watch video ↗",x.video));
  const names = el("div",null,"tags");
  names.append(link("Publisher link","?"+new URLSearchParams({namespace:x.namespace,name:x.name})));
  for (const name of aliases(x)) names.append(link("Default · "+name,"?"+new URLSearchParams({alias:name})));
  body.append(names,facts(statRows(x),"stats"),el("small","Unique launcher accounts. Sessions expire after 90 seconds without a check-in."));
  body.append(el("h2","Compatibility"),facts([
    ["Required",x.required.join(", ") || "None listed"],["Optional",x.optional.join(", ") || "None listed"],
    ["Minimum client FPS",x.minFps],["Recommended FPS",x.recommendedFps],
  ]));
  const features = new Map([
    ["webassembly",typeof WebAssembly === "object"],["webgpu",!!navigator.gpu],
    ["canvas",!!document.createElement("canvas").getContext("2d")],
    ["audio",!!window.AudioContext],["webgl2",typeof WebGL2RenderingContext !== "undefined"],
    ["local storage",storageAvailable()],
  ]);
  for (const [needs,reason] of [[x.required,"Missing requirement"],[x.optional,"Reduced functionality"]]) {
    const missing = needs.filter(k=>features.get(k.toLowerCase()) === false);
    if (missing.length) body.append(el("p",reason+" · "+missing.join(", "),"warning"));
  }
  if (x.degraded) body.append(el("p",x.degraded));
  body.append(el("h2","Session profile"),facts([
    ["Intended for",x.audience],["Target users",x.capacity],["Mode",x.topology],["Shards",x.shards],
    ["Server ticks/s",x.tickRate],["Target server FPS",x.serverFps],
  ]));
  if (x.shards > 1) body.append(el("p","Active by shard · "+(Object.entries(x.activeByShard).map(([n,k])=>"#"+n+" ("+k+")").join(", ") || "None active")));
  if (x.sha256) body.append(el("small",x.filename+" · "+Number(x.size).toLocaleString()+" bytes · SHA-256 "+x.sha256,"path"));
  for (const page of x.pages) body.append(markdown(page));
  if (data.namespaces.includes(x.namespace)) body.append(button("Publish new version",()=>publish(x)));
  if (data.actor.admin) body.append(curation(x));
  root.append(artwork(x),body);
}

async function refresh(id = app.snapshot()) {
  data = await api();
  const p = $("#platform"), before = p.value;
  p.replaceChildren(new Option("All platforms",""));
  for (const host of [...new Set(data.listings.flatMap(x=>x.platforms))].sort()) p.add(new Option(host,host));
  p.value = before;
  browse(id);
}
async function curate(command) {
  await api(command);
  await refresh();
}
function curation(x) {
  const section = el("section",null,"curation");
  const input = el("input");
  input.id = "alias";
  input.value = x.name;
  input.maxLength = 256;
  input.setAttribute("aria-label","Default alias");
  const assign = button("Set default",()=>curate({op:"alias",alias:input.value,id:x.id}),"assign");
  section.append(el("h2","Store admin"),
    button(x.featured ? "Unfeature" : "Feature",()=>curate({op:"feature",id:x.id,featured:!x.featured}),"feature"),
    input,assign);
  if (x.namespace !== "id") section.append(button(x.hidden ? "Restore release" : "Hide release",
    ()=>curate({op:"hide",id:x.id,hidden:!x.hidden}),"hide-release"));
  for (const alias of aliases(x)) section.append(button("Remove · "+alias,()=>curate({op:"alias",alias,id:""})));
  return section;
}

function groups() {
  const box = $("#form"), group = el("input"), member = el("input");
  group.id = "group"; member.id = "member";
  group.placeholder = "g-studio"; member.placeholder = "u-…";
  const error = el("p"); error.id = "form-error"; error.role = "alert";
  const change = async (op,namespace,member)=>{
    await curate({op,namespace,member});
    groups();
  };
  const a = el("label","Group namespace"), b = el("label","Publisher ID");
  a.append(group); b.append(member);
  box.replaceChildren(el("h2","Group publishers"),
    el("p","Grant an ID permission to publish and update all releases in a group. Removing access leaves existing releases available."),
    a,b,button("Grant access",()=>change("grant",group.value.trim(),member.value.trim()),"grant","primary"),error);
  for (const team of data.groups) {
    box.append(el("h3",team.namespace));
    for (const id of team.members) box.append(el("small",id,"path"),button("Revoke",()=>change("revoke",team.namespace,id)));
  }
  if (!$("#modal").open) $("#modal").showModal();
}
function publish(existing) {
  publishForm($("#form"),data,async command=>{
    const {id} = await putRelease(command,api);
    tab = "all";
    $("#search").value = $("#platform").value = "";
    await refresh(id);
    $("#modal").close();
    $("#title")?.scrollIntoView({block:"center"});
  },existing);
  $("#modal").showModal();
}

async function download(x) {
  const file = await api({op:"download",id:x.id});
  if (x.sha256) {
    const hash = new Uint8Array(await crypto.subtle.digest("SHA-256",await file.arrayBuffer()));
    if (Array.from(hash,b=>b.toString(16).padStart(2,"0")).join("") !== x.sha256)
      throw new Error("The package changed. Refresh the listing and try again.");
  }
  const a = el("a");
  a.href = URL.createObjectURL(file);
  a.download = x.filename;
  a.click();
  setTimeout(()=>URL.revokeObjectURL(a.href),30000);
  await refresh();
}
async function launch(x,shard) {
  if (!Number.isSafeInteger(shard) || shard < 1 || shard > x.shards) throw new Error("Choose a valid shard.");
  send("launch");
  if (app.records()?.launch !== x.id) throw new Error("Select a release first.");
  const local = x.namespace === "id";
  const external = $("#external"), frame = $("#session");
  $("#playing").textContent = x.title + (x.shards > 1 ? " · Shard "+shard : "");
  frame.hidden = !local;
  external.hidden = local;
  if (local) frame.src = withTarget(x.launch);
  else {
    external.replaceChildren("You are opening a publisher’s site. End this launcher session when you finish.");
    if (x.launch) {
      const destination = link("Continue to "+new URL(x.launch).host+" ↗",x.launch);
      external.append(el("br"),destination);
    }
  }
  session = data.actor.guest ? null : {id:x.id,shard};
  $("#player").showModal();
  if (session) await api({op:"ping",...session});
}
function leave() {
  $("#session").removeAttribute("src");
  $("#session").hidden = true;
  if (!session) return;
  const s = session;
  session = null;
  api({op:"leave",...s}).then(()=>refresh()).catch(report);
}
$("#player").onclose = leave;
$("#stop").onclick = ()=>$("#player").close();
$("#close").onclick = ()=>$("#modal").close();
window.addEventListener("pagehide",()=>{ if (session) { $("#player").close(); leave(); } });
setInterval(()=>{
  if (session) api({op:"ping",...session}).catch(report);
},30000);

async function start() {
  const params = new URLSearchParams(location.search);
  [app,data] = await Promise.all([WebWasmApp.load("./launchpad.wasm"),api()]);
  try { saved = new Set(JSON.parse(localStorage.getItem(key()) || "[]")); } catch {}
  $("#notice").textContent = "";
  const alias = params.get("alias")?.normalize("NFC");
  const byName = data.listings.find(x=>x.namespace === params.get("namespace") &&
    x.name === params.get("name")?.normalize("NFC"));
  const id = byName?.id ?? (alias ? (Object.hasOwn(data.aliases,alias) ? data.aliases[alias] : "") : params.get("id"));
  if ((alias || id || params.has("namespace")) && !data.listings.some(x=>x.id === id)) {
    $("#notice").textContent = "Listing not found. Choose a release from the catalog.";
  }
  $("#identity").textContent = "My ID · "+short(data.actor.id);
  $("#copy").hidden = false;
  $("#copy").onclick = async ()=>{
    try { await navigator.clipboard.writeText(data.actor.id); $("#copy").textContent = "Copied"; }
    catch { $("#identity").textContent = data.actor.id; }
  };
  $("#engine").textContent = "Roc · WebAssembly";
  $("#manage").hidden = !data.actor.admin;
  $("#manage").onclick = groups;
  $("#publish").disabled = false;
  $("#publish").onclick = ()=>data.actor.guest ? accountDialog() : publish();
  if (accounts) {
    $(".home").hidden = true;
    $("#account").hidden = false;
    $("#account").textContent = data.actor.guest ? "Sign in" : "Sign out";
    $("#account").onclick = ()=>data.actor.guest ? accountDialog() : signOut().catch(report);
    if (data.actor.guest) {
      $("#copy").hidden = true;
      $("#identity").textContent = "Guest · Sign in to publish";
    }
  }
  if (data.actor.admin && hasCommunity) {
    const scope = $("#scope");
    scope.hidden = false;
    const swap = el("a",community ? "Open private store" : "Manage public store");
    swap.href = community ? "./" : "?community=1";
    scope.append(community ? "Public store · Releases are visible to everyone. " : "Private store · ",swap);
  }
  $("#search").oninput = $("#platform").onchange = ()=>browse();
  $("#next").onclick = ()=>choose("next");
  $("#prev").onclick = ()=>choose("prev");
  for (const b of document.querySelectorAll("[data-tab]")) b.onclick = ()=>{ tab = b.dataset.tab; browse(); };
  window.addEventListener("keydown",e=>{
    if ($("dialog[open]") || e.target.closest("input,select,textarea,button,a") || e.altKey || e.ctrlKey || e.metaKey) return;
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      choose(e.key === "ArrowUp" ? "prev" : "next");
    }
    if (e.key === "Enter") $("#launch")?.click();
  });
  for (const host of [...new Set(data.listings.flatMap(x=>x.platforms))].sort()) $("#platform").add(new Option(host,host));
  browse(id);
  if (accounts && data.actor.guest && params.get("signin")==="1") {
    accountDialog();
  } else if (params.get("apps")==="1" || params.has("category") || params.has("q")) {
    openDirectory(params.get("category") || "",params.get("q") || "");
  }
  // Refresh the counters in place, preserving the current form or selection.
  setInterval(async ()=>{
    if (document.hidden || $("dialog[open]")) return;
    const x = selected();
    if (!x) return;
    try {
      const latest = (await api()).listings.find(row=>row.id === x.id);
      if (latest && selected() === x) {
        for (const k of ["active","users","peak","shardPeak","downloads","activeByShard"]) x[k] = latest[k];
        $("#detail .stats")?.replaceWith(facts(statRows(x),"stats"));
      }
    } catch(e) { report(e); }
  },60000);
  document.addEventListener("visibilitychange",()=>{
    if (document.visibilityState === "visible" && !$("dialog[open]")) refresh().catch(report);
  });
}
start().catch(e=>report(new Error("Could not load Launchpad. Reload after signing in. "+e.message)));
