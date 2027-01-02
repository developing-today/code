// Public Launchpad injects this module only into its hosted apps. The room
// lives outside the guest app. Its dedicated composer is the only write path.
// App commands, local files, records and explicit peer targets never enter it.
import { createReadPool, readJson, retryAfter, watchReads } from "./refresh.mjs";
import { followChat, chatTimeline } from "./live.mjs";
import { roomDrafts } from "./drafts.mjs";
import { followTools, objectTools, startFollowing } from "./follow.mjs";
import { groupPanel } from "./circles.mjs";
import { graphId, readContext, conversationURL, normalizeTarget } from "./discussion.mjs";
export { conversationURL };
import { addLinks, attachments, enrich, filters as makeFilters, linkTools, preview, targetInfo } from "./linked.mjs";
import { hasOverride } from "./target.mjs";
import { getSharedAudio } from "./audio.mjs";

// Standalone discussion embeds may ship only the community modules.
// Only the hosted Launchpad opts into the shared player profile layer.
let people = null;
const peopleReady =
  typeof document !== "undefined" && document.body?.hasAttribute("data-people") &&
  !hasOverride(new URL(location.href).searchParams)
    ? import("./people.mjs").then((m) => { people = m; return m; }).catch(() => null)
    : Promise.resolve(null);

const api = "/try/graph/api";
const validRoom = /^[a-z0-9][a-z0-9_-]{0,47}$/;
const rooms = new Map([["irc","chat"],["chat","chat"],["phpbb","forum"],["forums","forum"]]);

const forumSections=new Map([
  ["-","General discussion"],["games","Games & high scores"],["help","Help & troubleshooting"],
  ["ideas","Ideas & feedback"],["showcase","Projects & creations"],
]);
const publicLobbies=new Map([["forum","Forums"],["chat","Live chat"]]);
const sectionName=name=>forumSections.get(name)??"#"+name;
export function directoryLink(room,forum,section){
  if(typeof room!=="string"||!validRoom.test(room)||room==="connections"||room==="sprites")throw new Error("Invalid public room");
  const params=new URLSearchParams({app:forum?"forums":"irc",room});
  if(section){
    if(!forum||!/^(-|[a-z0-9][a-z0-9_-]{0,31})$/.test(section))throw new Error("Invalid forum section");
    params.set("section",section);
  }
  return "/try/player/?"+params;
}

// Fetch only on the standalone public surface, using the same destination
// guard as the message reader. Keep the default choices usable on failure.
function directory({room,forum,sections,guard,signal}){
  const box=element("nav",null,{class:"discussion-directory","aria-label":sections?"Forum sections":"Public room directory"});
  const rows=element("div");
  const note=element("small","",{role:"status"});
  const more=button("Show more",()=>load(cursor));
  const defaults=sections?forumSections:publicLobbies;
  const entries=new Map();
  let cursor=null,revision=0;
  function entry(name,counts){
    const title=sections?sectionName(name):publicLobbies.get(name)??"#"+name;
    let link=entries.get(name);
    if(!link){
      const href=sections?directoryLink(room,true,name):directoryLink(name,publicLobbies.has(name)?name==="forum":forum);
      link=element("a",null,{href});
      link.append(element("strong",title),element("small"));
      rows.append(link);
      entries.set(name,link);
    }
    const n=sections?counts?.topics:counts?.posts;
    const unit=sections?"topic":"post";
    link.lastChild.textContent=Number.isSafeInteger(n)?n.toLocaleString()+" "+unit+(n===1?"":"s"):"";
  }
  async function load(after){
    if(!guard()||signal.aborted)return;
    const current=++revision;
    more.disabled=true;
    note.textContent="Loading…";
    const query=new URLSearchParams({directory:sections?"sections":"rooms"});
    if(sections)query.set("room",room);
    if(after)query.set("after",after);
    try{
      const response=await fetch(api+"?"+query,{signal,cache:"no-store",redirect:"error",credentials:"omit",referrerPolicy:"no-referrer"});
      const page=await readJson(response);
      if(signal.aborted||!guard()||revision!==current)return;
      if(!response.ok||!Array.isArray(page.items))throw new Error();
      if(!after){
        entries.clear();rows.replaceChildren();
        for(const name of defaults.keys())entry(name);
      }
      for(const row of page.items)entry(row.name,row);
      cursor=page.next;
      if(!cursor)for(const name of defaults.keys()){
        if(!entries.get(name).lastChild.textContent)entry(name,{topics:0,posts:0});
      }
      more.textContent="Show more";
      more.hidden=!cursor;
      note.textContent="";
    }catch{
      if(signal.aborted||revision!==current)return;
      note.textContent="Directory unavailable. You can still open a room.";
      more.textContent="Retry";
      more.hidden=false;
    }finally{if(revision===current)more.disabled=false;}
  }
  for(const name of defaults.keys())entry(name);
  more.hidden=true;
  box.append(rows,note,more);
  load();
  return {box,reload:()=>load()};
}

export function defaultRoom(url, fallback, online = true) {
  if (!online || !["http:", "https:"].includes(url.protocol) || hasOverride(url.searchParams)) return null;
  const app = url.searchParams.get("app") ??
    (fallback === "platforms" ? url.searchParams.get("id") : null);
  if (app === "obsidian" || app === "vault") return null;
  const name = url.searchParams.get("room") ?? rooms.get(app) ?? app ?? fallback ?? "general";
  // Invalid explicit destinations must never silently redirect to the lobby.
  return validRoom.test(name) ? name : null;
}

export function postDraft(room, text, replyTo, pending, fields = {}) {
  if (!validRoom.test(room) || !text.trim()) throw new Error("Write a message before posting.");
  if (new TextEncoder().encode(text).length > 32768) throw new Error("Keep your message within 32 KiB of UTF-8 text.");
  const draft = {room,text,replyTo,...fields};
  if (pending && Object.keys(pending).length === Object.keys(draft).length+1 &&
      Object.keys(draft).every(k=>pending[k] === draft[k])) return pending;
  return {...draft,nonce:crypto.randomUUID()};
}

export function contentURL(item) {
  return item.object.kind === "pack" ? "/try/graph/?pack=" + encodeURIComponent(item.id) :
    api + "?blob=" + encodeURIComponent(item.id);
}

function element(tag, text, attributes = {}) {
  const node = document.createElement(tag);
  if (text != null) node.textContent = text;
  for (const [key, value] of Object.entries(attributes)) node.setAttribute(key, value);
  return node;
}

function button(label, action) {
  const control = element("button", label, {type:"button"});
  control.onclick = action;
  return control;
}

function short(id) {
  if(/^u-[a-f0-9]{64}$/.test(id))return "Member";
  return id.length > 22 ? id.slice(0,7) + "…" + id.slice(-9) : id;
}


export async function roomRequest(guard, signal, room, filters, post) {
  if (!guard()) {
    throw new Error("Public room disconnected.");
  }
  const params = new URLSearchParams({details:"1",...(filters?.id ? {} : {room}),...filters});
  const response = await fetch(post ? api : api+"?"+params, {
    ...(post ? {method:"POST",headers:{"Content-Type":"application/json","X-ID-Viewer":post.viewer},body:JSON.stringify(post)} : {}),
    signal, cache:"no-store", redirect:"error", credentials:"same-origin", referrerPolicy:"no-referrer",
  });
  const data = await readJson(response);
  signal.throwIfAborted();
  if (!response.ok) {
    const error = new Error(data.error || "Unable to reach the public room.");
    error.status = response.status;
    error.retryAfterMs = retryAfter(response);
    error.accountChanged = post && (response.status===401 || response.status===409);
    throw error;
  }
  return data;
}

// The public room is the primary interface for Chat and Forums. Keep
// local Roc inputs separate even if the guest finishes loading first.
export function primaryRoom(url) {
  return rooms.has(url.searchParams.get("app")) && defaultRoom(url) !== null;
}

export async function readMessage(item, send = fetch) {
  if (item.object.kind !== "file" || item.object.format !== "text" ||
      !(item.object.size > 0 && item.object.size <= 32768)) throw new Error("Invalid message.");
  const response = await send(contentURL(item), {
    credentials:"omit", redirect:"error", mode:"same-origin", referrerPolicy:"no-referrer",
  });
  if (!response.ok) throw new Error("Message unavailable.");
  const bytes = await response.arrayBuffer();
  if (bytes.byteLength !== item.object.size) throw new Error("Incomplete message.");
  return new TextDecoder("utf-8", {fatal:true,ignoreBOM:true}).decode(bytes);
}

// A readable first line keeps topics compatible with plain-text clients.
// Replies keep their existing graph edge and never inherit a draft title.
export function postText(room, title, body, replyTo) {
  if (room !== "forum" || replyTo || !title.trim() || !body.trim()) return body;
  return title.trim()+"\n\n"+body;
}

// Chronological ordering inside Conversation: root topic first, then direct
// replies oldest-first so a conversation reads naturally top-to-bottom.
export function orderThreadItems(items, parent = null, isThread = false) {
  const list = Array.isArray(items) ? [...items] : [];
  if (!isThread) return parent ? [parent, ...list] : list;
  const parentId = parent?.id ?? null;
  const filtered = parentId ? list.filter(item => item && item.id !== parentId) : list.filter(Boolean);
  filtered.sort((a, b) => {
    const timeA = Number(a.created ?? 0);
    const timeB = Number(b.created ?? 0);
    if (Number.isFinite(timeA) && Number.isFinite(timeB) && timeA !== timeB) return timeA - timeB;
    const seqA = Number(a.seq ?? 0);
    const seqB = Number(b.seq ?? 0);
    if (Number.isFinite(seqA) && Number.isFinite(seqB) && seqA !== seqB) return seqA - seqB;
    return String(a.id ?? "").localeCompare(String(b.id ?? ""));
  });
  return parent ? [parent, ...filtered] : filtered;
}

// Flatten a reply graph with depth metadata while preventing infinite recursion
// on cyclic replyTo references via a load-once seenIds set.
export function collectNestedReplies(items, rootId = null, seenIds = new Set(), maxDepth = 4) {
  const list = Array.isArray(items) ? items.filter(Boolean) : [];
  const byParent = new Map();
  const byId = new Map();
  for (const item of list) {
    byId.set(item.id, item);
    const key = item.replyTo ?? null;
    if (!byParent.has(key)) byParent.set(key, []);
    byParent.get(key).push(item);
  }
  for (const group of byParent.values()) {
    group.sort((a, b) => (Number(a.created ?? 0) - Number(b.created ?? 0)) || (Number(a.seq ?? 0) - Number(b.seq ?? 0)));
  }
  const out = [];
  function walk(parentId, depth, path) {
    const children = byParent.get(parentId) ?? [];
    for (const child of children) {
      if (path.has(child.id) || seenIds.has(child.id)) {
        out.push({ item: child, depth: Math.min(depth, maxDepth), cycle: true, refId: child.id });
        continue;
      }
      seenIds.add(child.id);
      out.push({ item: child, depth: Math.min(depth, maxDepth), cycle: false, refId: null });
      const nextPath = new Set(path);
      nextPath.add(child.id);
      walk(child.id, depth + 1, nextPath);
    }
  }
  if (rootId != null) {
    seenIds.add(rootId);
    walk(rootId, 1, new Set([rootId]));
  }
  for (const item of list) {
    if (!seenIds.has(item.id)) {
      if (item.replyTo && byId.has(item.replyTo) && item.replyTo !== rootId) continue;
      seenIds.add(item.id);
      out.push({ item, depth: rootId != null ? 1 : 0, cycle: false, refId: null });
      walk(item.id, (rootId != null ? 2 : 1), new Set([item.id]));
    }
  }
  // Break any disconnected replyTo cycles safely so every item renders once.
  for (const item of list) {
    if (!seenIds.has(item.id)) {
      seenIds.add(item.id);
      out.push({ item, depth: rootId != null ? 1 : 0, cycle: false, refId: null });
      walk(item.id, (rootId != null ? 2 : 1), new Set([item.id]));
    }
  }
  return out;
}

export function formatReplyPreviewText(text, maxLen = 120) {
  if (typeof text !== "string") return "";
  const split = text.indexOf("\n\n");
  const body = split > 0 && split <= 120 && !text.slice(0, split).includes("\n") ? text.slice(split + 2) : text;
  const compact = body.replace(/\s+/g, " ").trim();
  const chars = Array.from(compact);
  return chars.length > maxLen ? chars.slice(0, maxLen).join("") + "…" : compact;
}

// Only exact, standalone starting deals may become playable. Reconstruct
// the URL locally and take the game name from the bundled Midway catalog.
export async function startingDeal(text, origin, load = () => import("../player/midway.mjs")) {
  const prefix = origin + "/try/player/?app=";
  if (!text.includes(prefix)) return null;
  let games;
  for (const line of text.split(/\r?\n/)) {
    if (!line.startsWith(prefix)) continue;
    const match = /^([a-z0-9-]{1,80})&seed=([0-9]{1,16})$/.exec(line.slice(prefix.length));
    if (!match) continue;
    const [,id,seed] = match;
    games ??= (await load()).midway;
    const game = games.get(id);
    if (["cards","dice","casino"].includes(game?.family)) {
      return {id, name:game.name, href:prefix + id + "&seed=" + seed};
    }
  }
  return null;
}

export function mountEmbeddedRoom(host, options) {
  if (!options.guard() || options.signal.aborted) throw new Error("Public room disconnected.");
  mount("links",{...options,host});
}

function mount(room,embed) {
  const signal = embed?.signal || new AbortController().signal;
  const host = embed?.host || document.querySelector("[data-public-room]") || document.createElement("aside");
  if (!host.isConnected) (document.querySelector("main") || document.body).append(host);
  const primary = !embed && host.hasAttribute("data-public-room") && primaryRoom(new URL(location.href));
  // Android WebView can return onLine=false while serving this HTTPS page.
  // Only a top-level, first-party Chat or Forums page may check the room
  // directly. Keep explicit targets, embedded pages and offline apps isolated.
  const android = primary && window === window.top && location.protocol === "https:" &&
    location.origin === new URL(import.meta.url).origin && /IDLaunchpadAndroid\//.test(navigator.userAgent);
  const guard = embed?.guard || (() => {
    const url = new URL(location.href);
    if (room !== defaultRoom(url,document.body.dataset.graphRoom)) return false;
    return pageConnected() || (android && window === window.top &&
      url.pathname === "/try/player/" && primaryRoom(url));
  });
  const peopleEnabled = () => !!people && document.body.hasAttribute("data-people") && guard();
  const request = (room,filters,post) => roomRequest(guard,signal,room,filters,post);
  let reachable = false;
  if (primary) {
    const local = element("details",null,{id:"local-workspace"});
    document.getElementById("status").before(host,local);
    local.append(element("summary","On this device"),
      element("p","This workspace caches drafts in this browser profile. Published posts and synced account data are stored on Cloudflare."));
    for (const id of ["autosave","status","surface","controls","restart"]) {
      const node=document.getElementById(id);
      if (node) local.append(node);
    }
    // The standalone reader owns the first screen. Keep the local player
    // and its controls together behind the device workspace disclosure.
    if(room!=="connections"){
      const header=document.querySelector("main > header");
      const card=document.getElementById("player-card");
      if(header)local.append(header);
      if(card)local.append(card);
    }
    host.dataset.primary = "true";
  }
  const root = host.attachShadow({mode:"open"});
  // Keep app shortcuts from consuming text typed in the composer.
  root.addEventListener("keydown", event => event.stopPropagation());
  const panel = element("details");
  root.append(element("link",null,{rel:"stylesheet",href:"/try/community/panel.css"}),
    element("link",null,{rel:"stylesheet",href:"/try/community/follow.css"}),panel);
  const summary = element("summary",room === "connections" ? "Browse public collections" :
    (primary ? "Public · #" : "Public discussion · #")+room);
  const status = element("p", "", {role:"status"});
  const list = element("ol", null, {"aria-label":"Newest posts first"});
  const forum = embed ? embed.mode==="forum" : primary && room!=="connections"
    ? rooms.get(new URL(location.href).searchParams.get("app"))==="forum" : room==="forum";
  const chat = primary && !forum && room!=="connections";
  const badge = element("span","Connecting…",{class:"chat-connection"});
  const jump = button("New messages ↓",()=>{});
  jump.className="chat-jump";
  jump.hidden=true;
  const timeline = chat && chatTimeline(list,jump,signal);
  if (chat) {
    panel.classList.add("conversation");
    list.dataset.room=room;
    list.setAttribute("role","log");
    list.setAttribute("aria-relevant","additions");
    list.tabIndex=0;
    summary.append(badge);
  }
  panel.classList.add(forum ? "forum" : "chat");
  const params = embed ? new URLSearchParams() : new URL(location.href).searchParams;
  const initial = embed ? embed.thread : params.get("thread");
  let target, quote, contextError;
  if (embed) target = normalizeTarget(embed.target);
  else if (!primary && (params.has("target") || params.has("quote"))) {
    contextError = "Open linked discussions in Chat or Forum.";
  } else if (primary) {
    try { ({target,quote} = readContext(params,room)); }
    catch (error) { contextError = error.message; }
  }
  const boards=primary && forum && !target && !quote && !contextError && room!=="links";
  const section=boards ? params.get("section") : null;
  if(section)try{directoryLink(room,true,section);}catch(error){contextError=error.message;}
  const subject = target && targetInfo(target,forum);
  const quotation = element("section",null,{class:"quotation"});
  const extra = attachments(viewerOptions);
  const filter = makeFilters(()=>changeView(null,topics));
  let contextLoaded = false;
  let thread = room !== "connections" && (primary || embed) ? initial : null;
  let topics = forum;
  let index,sectionBar;
  const refresh = button("Refresh", () => {index?.reload();load();});
  const home = button(forum ? "Topics" : "All messages", () => changeView(null,forum));
  const activity = button("All posts", () => changeView(null,false));
  const heading = element("h3", null, {class:"context"});
  let drafts, needsImage = false, imageHash;
  // Never mix drafts for two linked objects or two different quoted posts.
  function openDrafts(source = quote) {
    const scope=section?[room,"section",section]:target || source ? [room,target,source] : room;
    return roomDrafts(viewer,scope,forum);
  }
  const older = button("Older posts", () => load(next));
  if (room !== "connections") {
    const links = element("nav",null,{class:"tools","aria-label":"Public rooms"});
    if (primary) links.append(button("Change room",()=>{
      const dialog=element("dialog",null,{"aria-label":"Open a public room"});
      const form=element("form",null,{class:"switch-room"});
      const name=element("input",null,{required:"",maxlength:48,autocapitalize:"none",autocomplete:"off",
        "aria-label":"Room name",value:room,spellcheck:"false"});
      const error=element("p","",{role:"alert"});
      const actions=element("div",null,{class:"tools delivery"});
      actions.append(button("Cancel",()=>dialog.close()),element("button","Open room",{type:"submit"}));
      const browsing=new AbortController();
      const rooms=directory({room,forum,guard,signal:browsing.signal});
      form.append(element("strong","Browse public rooms"),rooms.box,
        element("strong","Open or start a room by name"),name,
        element("p","Use lowercase letters, numbers, dashes or underscores. Anyone with the room name can read its posts."),
        error,actions);
      form.onsubmit=event=>{
        event.preventDefault();
        const value=name.value.trim().toLowerCase();
        if (!validRoom.test(value) || value==="connections" || value==="sprites") {
          error.textContent="Choose another name starting with a letter or number.";
          return;
        }
        if (busy) return;
        const url=new URL(location.href);
        url.searchParams.set("room",value);
        for (const key of ["thread","quote","target","section"]) url.searchParams.delete(key);
        location.assign(url);
      };
      dialog.append(form);
      dialog.onclose=()=>{browsing.abort();dialog.remove();};
      root.append(dialog);
      dialog.showModal();
      rooms.box.querySelector("a")?.focus();
    }));
    for (const [name, app, destination] of [["Chat","irc","chat"],["Forums","forums","forum"]]) {
      if (room !== destination) links.append(element("a",name,{href:"/try/player/?app="+app}));
    }
    links.append(element("a","Connections",{href:"/try/graph/"}));
    panel.append(summary,links);
    links.classList.add("destinations");
  }
  const login = element("a", "Sign in at Launchpad to post", {href:"/try/store/?signin=1"});
  login.className="login";
  if (android) {
    login.target = "_self";
    login.textContent = "Sign in to this app to post";
    login.append(element("br"),element("small","Choose Google or your device ID, then return here to post."));
    status.textContent = "Connecting to #"+room+"…";
  }
  const composer = element("form", null, {autocomplete:"off","aria-label":"Post to #"+room});
  const feedback = element("small", "", {class:"draft-state"});
  const row = element("div", null, {class:"tools delivery"});
  const title = element("input", null, {maxlength:120, placeholder:"Topic title (optional)", "aria-label":"Topic title"});
  const input = element("textarea", null, {rows:2, required:"", maxlength:32768,
    "aria-label":"Message to everyone in #"+room, placeholder:"Write a public message…"});
  const send = element("button","Post publicly",{type:"submit"});
  const reply = element("span",null,{class:"reply-label"});
  const cancel = button("Cancel reply", () => {
    if (thread) changeView(null);
    else setReply();
  });
  composer.className = "public-composer";
  composer.append(quotation,reply,cancel,title,input,extra.box);
  extra.bind(input);
  function draftText(parent, image = extra.hasImage || needsImage) {
    const body = !input.value.trim() && image ? "Picture" : input.value;
    return postText(forum ? "forum" : room,title.value,body,parent);
  }
  // Read only the host's public opening link, never a snapshot or the
  // current URL. A restored game may change or lose its starting deal.
  const deal = document.getElementById("deal");
  const source = document.getElementById("deal-url");
  const insert = button("Insert starting deal", async () => {
    const target = replyTo;
    const link = await startingDeal(source.value, location.origin).catch(()=>null);
    if (busy || composer.hidden || deal.hidden || replyTo !== target) return;
    if (!link || source.value !== link.href || document.body.dataset.midway !== link.id) {
      status.textContent = "No starting deal is available for this game.";
      return;
    }
    if (!input.value.split("\n").includes(link.href)) {
      input.value += (input.value && !input.value.endsWith("\n") ? "\n" : "") + link.href;
    }
    edited();
    input.focus();
  });
  if (!embed && deal && source) {
    const refreshDeal = () => { insert.hidden = deal.hidden; };
    new MutationObserver(refreshDeal).observe(deal,{attributes:true,attributeFilter:["hidden"]});
    refreshDeal();
    composer.append(insert);
  }
  const discard = button("Discard", () => {
    if (!busy && confirm("Discard this unsent draft?")) {
      title.value = input.value = "";
      extra.restore(null,replyTo || section);
      needsImage = false;
      edited();
      input.focus();
    }
  });
  discard.hidden=true;
  row.append(discard,send);
  composer.append(row,feedback);
  login.hidden = composer.hidden = older.hidden = true;
  const tools = element("div", null, {class:"tools navigation"});
  tools.append(home,activity,refresh,element("a","Recent activity",{
    href:"/try/store/#activity/room/"+room,
  }),login);
  if (!summary.isConnected) panel.append(summary);
  const guidance=element("p",room === "connections" ? "Open a collection to review its ID before importing." :
    "Anyone can read this room. Only posts you send here are public.",{class:"guidance"});
  panel.append(guidance, tools, heading, composer, status, list, older);
  if (subject) tools.before(subject);
  if (room !== "connections") tools.after(filter.box);
  const scope = () => {
    if (room==="connections" || contextError || (room==="links" && !target && !thread)) return null;
    const selected = {room};
    if (target) selected.target = target;
    if (thread) selected.thread = thread;
    else if(section==="-")return null;
    else if(section)selected.category=section;
    else if (filter.values.category) selected.category = filter.values.category;
    return selected;
  };
  const saved = followTools({scope,guard,signal});
  (room==="connections" ? tools : filter.box).after(saved);
  if (!embed) {
    tools.before(linkTools(params.get("app") || document.body.dataset.graphRoom || "everyday",forum));
    if (people) {
      root.append(groupPanel(peopleEnabled,people));
    } else {
      peopleReady.then((loaded) => {
        if (!signal.aborted) root.append(groupPanel(peopleEnabled, loaded));
      });
    }
  }
  if (chat) {
    // Keep the room and the input adjacent. Graph tools and subscriptions
    // stay reachable without pushing the conversation below the fold.
    const top=panel.querySelector(".destinations");
    const routes=element("nav",null,{class:"tools chat-routes","aria-label":"Explore"});
    routes.append(...top.querySelectorAll("a"),tools.querySelector("a"));
    top.append(refresh);
    // Place discard next to the attachment controls, leaving a single send button.
    discard.className="chat-discard";
    composer.append(discard);
    const feed = element("div",null,{class:"chat-window"});
    feed.append(list,jump);
    older.className="chat-history";
    status.className="chat-status";
    extra.box.classList.add("chat-attach");
    input.setAttribute("enterkeyhint","send");
    guidance.textContent="Anyone can read this room. Messages and pictures are public.";
    panel.insertBefore(heading,top.nextSibling);
    heading.after(home,older,feed,status,login,composer,guidance,routes);
    if (subject) heading.before(subject);
    tools.hidden=true;
  }
  // The standalone public reader keeps its own scrolling region. Embedded
  // discussions and offline workspaces retain their host's document flow.
  const reader=primary && room!=="connections";
  let peopleButton, closeOptions;
  if (reader) {
    panel.classList.add("room-reader");
    const tabs=element("nav",null,{class:"room-tabs","aria-label":"Community"});
    const back=element("a","‹ Home",{href:"/try/store/"});
    tabs.append(back);
    for(const [label,id] of [["Chat","irc"],["Forums","forums"]]){
      const tab=element("a",label,{href:"/try/player/?app="+id});
      if(forum===(id==="forums"))tab.setAttribute("aria-current","page");
      tabs.append(tab);
    }
    root.insertBefore(tabs,panel);
    summary.firstChild.textContent="#"+room+" · Public";
    const destinations=panel.querySelector(".destinations");
    const change=destinations.querySelector("button");
    change.textContent="Rooms";
    change.setAttribute("aria-label","Change room");
    const nav=element("nav",null,{class:"room-nav","aria-label":"Room controls"});
    const options=element("section",null,{class:"room-options",id:"room-options","aria-label":"Room tools"});
    const toggle=button("Tools",()=>showOptions(options.hidden));
    toggle.setAttribute("aria-controls",options.id);
    function showOptions(open) {
      options.hidden=!open;
      toggle.setAttribute("aria-expanded",String(open));
    }
    closeOptions=()=>showOptions(false);
    closeOptions();
    options.addEventListener("keydown",event=>{
      if (event.key==="Escape") {
        closeOptions();
        toggle.focus();
      }
    });
    peopleButton=button("People",()=>{
      if (viewer && peopleEnabled()) people.inspectPerson(viewer,viewer,null,true);
    });
    peopleButton.title="Friends and messages";
    peopleButton.setAttribute("aria-label","People, friends and messages");
    peopleButton.hidden=true;
    const feed=chat ? panel.querySelector(".chat-window") : element("div",null,{class:"topic-window"});
    if (!chat) {
      list.tabIndex=0;
      feed.append(list);
      destinations.append(tools.querySelector("a"));
    }
    const routes=panel.querySelector(".chat-routes") || destinations;
    const linkBox=panel.querySelector(":scope > .link-tools");
    nav.append(home,...(forum ? [activity] : []),change,refresh,toggle);
    if (chat) nav.prepend(peopleButton);
    else options.append(peopleButton);
    options.append(routes,filter.box,saved,guidance);
    if (linkBox && linkBox!==filter.box) options.prepend(linkBox);
    const body=element("div",null,{class:"room-body"});
    const page=element("div",null,{class:"room-feed"});
    if (subject) page.append(subject);
    if(boards&&!contextError){
      if(section){
        sectionBar=element("nav",null,{class:"current-section","aria-label":"Current section"});
        sectionBar.append(element("a","‹ Sections",{href:directoryLink(room,true)}),element("strong",sectionName(section)));
        // The current section owns new topic placement. Replies inherit it
        // from their parent on the server. Avoid competing category inputs.
        filter.box.querySelector('[aria-label="Filter by category"]').hidden=true;
      }else{
        sectionBar=element("details",null,{class:"forum-index"});
        index=directory({room,forum,sections:true,guard,signal});
        sectionBar.append(element("summary","Forum sections"),index.box);
        sectionBar.open=!thread;
      }
      page.append(sectionBar);
    }
    page.append(heading,feed,older);
    if (chat) page.prepend(older);
    const footer=element("div",null,{class:"room-footer"});
    footer.append(status,login,composer);
    if(boards){
      const compose=button("+ New topic",()=>{
        const open=footer.classList.toggle("writing");
        compose.textContent=open?"Hide editor":"+ New topic";
        compose.setAttribute("aria-expanded",String(open));
        if(open) title.focus();
      });
      compose.className="write-topic";
      compose.setAttribute("aria-expanded","false");
      footer.insertBefore(compose,composer);
    }
    body.append(nav,options,page,footer);
    panel.replaceChildren(summary,body);
    input.rows=1;
    extra.box.classList.add("reader-attachment");
    discard.className="reader-discard";
    const response=element("div",null,{class:"reader-response"});
    response.append(reply,cancel);
    const line=element("div",null,{class:"reader-line"});
    line.append(extra.box,input,row);
    composer.prepend(quotation,response,title,line);
    composer.append(discard);
    // The Android keyboard can resize only the visual viewport. Keep the
    // focused draft visible without dragging the page back to its header.
    const viewport=window.visualViewport;
    let frame=0;
    function fit() {
      if (frame) return;
      frame=requestAnimationFrame(()=>{
        frame=0;
        const top=panel.getBoundingClientRect().top;
        const offset=viewport?.offsetTop || 0;
        const visible=viewport?.height || innerHeight;
        // Ignore upward document scrolling so local groups and workspace
        // beneath the reader remain reachable.
        const space=visible-Math.max(0,top+scrollY)-6;
        panel.style.setProperty("--reader-height",Math.floor(space)+"px");
        panel.classList.toggle("short-room",space<440);
        if (root.activeElement===input && !document.hidden && panel.open) {
          const bottom=input.getBoundingClientRect().bottom;
          if (bottom>offset+visible) input.scrollIntoView({block:"nearest"});
        }
      });
    }
    const resize=new ResizeObserver(fit);
    resize.observe(summary);
    const parent=host.parentElement;
    for (const node of parent?.children ?? []) {
      if (node===host) break;
      resize.observe(node);
    }
    window.addEventListener("resize",fit,{signal});
    viewport?.addEventListener("resize",fit,{signal});
    input.addEventListener("focus",fit,{signal});
    signal.addEventListener("abort",()=>resize.disconnect(),{once:true});
    fit();
  }
  let viewer, next, replyTo, pending, busy = false, browsingHistory = false;
  const byline = id => /^u-[0-9a-f]{64}$/.test(id) && peopleEnabled() ? people.personBadge(id,viewer) : null;
  const nameHint = element("span"," Tap a name to inspect the ID or set a private nickname.");
  guidance.append(nameHint);
  nameHint.hidden = true;

  function removeQuote() {
    const plain = openDrafts(null);
    const prior = plain.read();
    const keep = input.value || title.value || extra.dirty || needsImage;
    if (keep && prior && !confirm("Replace the saved draft in this room with the unquoted message?")) return;
    drafts.write(null,"","");
    drafts = plain;
    quote = null;
    quotation.replaceChildren();
    const url = new URL(location.href);
    url.searchParams.delete("quote");
    history.replaceState(null,"",url);
    if (keep) edited();
    else setReply(null,false,true);
  }

  // Only a public event can be quoted. Neither attribution nor preview text
  // comes from the URL. A broken destination never falls back to the lobby.
  async function resolveContext(reader = signal) {
    if (contextError) throw new Error(contextError);
    if (contextLoaded) return;
    if (quote || (target && graphId.test(target))) {
      const source = await roomRequest(guard,reader,room,{id:quote || target});
      reader.throwIfAborted();
      if (quote) {
        if (!source.room) throw new Error("Only published posts can be quoted.");
        quotation.replaceChildren(element("strong","Quoting a public post"),
          preview(source,conversationURL,contentURL,byline),button("Remove quote",removeQuote));
      } else {
        const obj = source.object;
        const detail = obj.label || obj.relation || obj.key;
        subject.append(element("p",detail ? obj.kind+" · "+detail : obj.kind));
        if (source.room) subject.append(preview(source,conversationURL,contentURL,byline));
        else if (obj.kind === "file") subject.append(element("a","Download public file",{href:contentURL(source),download:""}));
        else subject.append(element("code",JSON.stringify(obj)));
      }
    }
    contextLoaded = true;
  }

  function describeView() {
    saved.dispatchEvent(new Event("scopechange"));
    if (primary) {
      const url = new URL(location.href);
      if (thread === null) url.searchParams.delete("thread");
      else url.searchParams.set("thread",thread);
      if (quote && !contextError) {
        if (thread === null) url.searchParams.set("quote",quote);
        else url.searchParams.delete("quote");
      }
      if (url.href !== location.href) history.replaceState(null,"",url);
    }
    home.hidden = !forum && thread === null;
    activity.hidden = !forum;
    panel.classList.toggle("topic-list",boards && !thread);
    const topicsActive = !thread && topics;
    const activityActive = !thread && !topics;
    home.setAttribute("aria-pressed",String(topicsActive));
    activity.setAttribute("aria-pressed",String(activityActive));
    if (topicsActive) home.setAttribute("aria-current","true");
    else home.removeAttribute("aria-current");
    if (activityActive) activity.setAttribute("aria-current","true");
    else activity.removeAttribute("aria-current");
    const roomBtn = root.querySelector('.room-nav button[aria-label="Change room"]');
    if (roomBtn) {
      if (thread !== null) roomBtn.removeAttribute("aria-current");
      else if (!forum) roomBtn.setAttribute("aria-current","true");
    }
    if(sectionBar){
      sectionBar.hidden=!!thread||(!section&&!topics);
      if (!section && !thread && topics && !sectionBar.dataset.visited) {
        sectionBar.open=true;
        sectionBar.dataset.visited="true";
      }
    }
    heading.textContent = thread !== null ? "Conversation" : boards && topics && !section ? "Latest topics" : "";
    list.setAttribute("aria-label", chat ? "Messages, oldest first" : thread !== null ? "Original post and replies, oldest first" : topics ? "Newest topics first" : "Newest posts first");
    older.textContent = chat ? "Earlier messages" : thread !== null ? "Older replies" : topics ? "Older topics" : "Older posts";
  }
  describeView();

  // The room draft, each reply and an interrupted delivery keep independent
  // state. Restoring a draft never triggers a network write.
  function describeDraft(note) {
    const text = draftText(replyTo);
    const bytes = new TextEncoder().encode(text).length;
    // A collapsed attachment must still identify what will go public.
    if (reader) extra.box.classList.toggle("has-fields",extra.dirty || needsImage);
    discard.hidden = !title.value && !input.value && !extra.dirty && !needsImage;
    if (needsImage) note = "Image missing. Reattach it or choose Remove image before posting.";
    else if (extra.snapshot().file) note += " · Images must be reattached after reload.";
    feedback.textContent = [note,bytes>24576 ? bytes.toLocaleString()+" / 32,768 bytes" : ""].filter(Boolean).join(" · ");
    feedback.classList.toggle("warning",needsImage || bytes>32768 || note.includes("only in this tab"));
  }
  function persist() {
    if (!drafts) return;
    const live=extra.snapshot();
    const note=drafts.write(replyTo,input.value,title.value,pending?.nonce,{
      category:pending?.category??live.category,needsImage:!!(needsImage || live.file || live.image),imageHash,
      live:live.file || live.image ? live : undefined,
    });
    describeDraft(note);
  }
  function edited() {
    pending=undefined;
    imageHash=undefined;
    persist();
  }
  function viewerOptions(local) {
    const actor=viewer, parent=replyTo, draft=drafts;
    const attach=actor && !composer.hidden ? picture=>{
      if (!guard() || busy || composer.hidden || viewer!==actor || replyTo!==parent || drafts!==draft)
        throw Error("Room or account changed. Open the picture again.");
      if (!local && (extra.hasImage || needsImage) && !confirm("Replace the picture in your draft?")) return;
      extra.attach(picture);
      needsImage=false;
      edited();
      return input;
    } : null;
    return {signal,local,attach};
  }
  function imageChanged() {
    const {file,image}=extra.snapshot();
    if (file || image) needsImage=false;
    if (imageHash && pending) persist();
    else edited();
  }
  extra.box.addEventListener("input",event=>{
    if (event.target.type==="file") return;
    if (event.target.getAttribute("aria-label")==="Post category") edited();
    else imageChanged();
  });
  extra.box.addEventListener("change",event=>{
    if (event.target.type==="file") imageChanged();
  });
  extra.box.addEventListener("click",event=>{
    if (event.target.matches("button") && !event.target.closest(".picture-preview")) {
      needsImage=false;
      edited();
    }
  });
  input.oninput = title.oninput = edited;
  input.addEventListener("keydown",event=>{
    if (event.key==="Enter" && !event.isComposing && event.keyCode!==229 &&
        (chat ? !event.shiftKey && !event.altKey : event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      if (!busy && !event.repeat) composer.requestSubmit();
    }
  });
  function setReply(item, focus = true, restore = false) {
    if (restore || replyTo !== item?.id) {
      const draft = drafts?.read(item?.id);
      input.value = draft?.text ?? "";
      title.value = draft?.title ?? "";
      extra.restore(draft?.live ?? {category:draft?.category},item || section);
      needsImage = !!draft?.needsImage && !draft.live;
      imageHash = draft?.imageHash;
      if (needsImage) extra.box.open=true;
      pending = draft?.nonce ? {room, viewer, replyTo:item?.id, nonce:draft.nonce,
        ...(target ? {target} : {}),...(!item && quote ? {quote} : {}),
        ...(draft.category?.trim() ? {category:draft.category.trim().toLowerCase()} : {}),
        text:draftText(item?.id)} : undefined;
      replyTo = item?.id;
      describeDraft(!input.value && !title.value && !extra.dirty ? "" :
        pending ? "Delivery unconfirmed. Send again to retry." :
        draft?.saved ? "Draft saved on this device" : "Draft only in this tab");
    }
    if (restore || item || focus) drafts?.select(replyTo);
    quotation.hidden = !!item;
    cancel.hidden = !item;
    title.hidden = !forum || !!item;
    input.rows=reader || chat ? 1 : forum && !item ? 3 : 2;
    input.placeholder = item ? "Write a public reply…" : forum ? "Start a public discussion…" : "Write a public message…";
    send.textContent = item ? "Reply publicly" : forum ? "Post public topic" : chat ? "Send" : "Post publicly";
    reply.replaceChildren();
    if (item) reply.append("Replying to ", byline(item.actor) ?? short(item.actor), " · " + item.id.slice(-9));
    if (item && focus) {
      closeOptions?.();
      input.focus({preventScroll:reader});
      if (reader) {
        const node=root.getElementById(item.id);
        if (node) node.scrollIntoView({block:"nearest"});
      }
    }
  }

  function forgetAccount() {
    root.querySelector("dialog.picture-viewer")?.close();
    const discarded = drafts?.clear();
    drafts=undefined;
    pending=undefined;
    input.value = title.value = "";
    setReply(null,false,true);
    return discarded;
  }

  function changeView(target, showTopics = topics) {
    if (busy) return;
    closeOptions?.();
    thread = target;
    topics = showTopics;
    describeView();
    setReply(null,false);
    drafts?.select();
    if (chat) timeline.clear();
    else list.replaceChildren();
    next = null;
    older.hidden = composer.hidden = true;
    load();
    heading.scrollIntoView({block:"nearest"});
  }
  setReply();

  function message(item, text) {
    const section = element("div",null,{class:"post-body"});
    const split = text.indexOf("\n\n");
    if (forum && !item.replyTo && split > 0 && split <= 120 && !text.slice(0,split).includes("\n")) {
      section.append(element("h3",text.slice(0,split),{dir:"auto"}));
      text = text.slice(split+2);
    }
    section.append(element("p",text,{dir:"auto"}));
    startingDeal(text,location.origin).then(link=>{
      if (link) {
        const attrs = { href: link.href, class: "challenge" };
        try {
          if (new URL(link.href, location.href).origin !== location.origin) {
            attrs.target = "_blank";
            attrs.rel = "noopener noreferrer";
          }
        } catch {}
        section.append(element("a","Play " + link.name + " · same deal",attrs));
      }
    }).catch(()=>{}); // The message remains readable if Midway is unavailable.
    return section;
  }

  // An incremental read may change the viewer without returning any rows.
  // Retain expanded messages and scroll position when updating existing cards.
  const syncViewer = new WeakMap();
  const messagesForRow = new WeakMap();
  const replyLinkForRow = new WeakMap();
  const parentFallback = "Go to original message";

  function refreshReplyLinks() {
    const loaded = new Map(Array.from(list.children, row => [row.id, messagesForRow.get(row)]));
    for (const row of list.children) {
      const link = replyLinkForRow.get(row);
      if (!link) continue;
      const source = loaded.get(messagesForRow.get(row).replyTo);
      const label = source ? parentFallback + " by " + (source.actor === viewer ? "you" : short(source.actor)) : parentFallback;
      const start = typeof source?.text === "string" ? source.text.slice(0, 240) : "";
      const excerpt = Array.from(start.replace(/[\s\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]+/g, " ").trim());
      const preview = excerpt.slice(0, 48).join("") + (excerpt.length > 48 ? "…" : "");
      const visible = preview ? label + ": " + preview : label;
      if (link.textContent !== visible) {
        if (preview) link.replaceChildren(label + ": ", element("bdi", preview, {dir:"auto"}));
        else link.textContent = label;
      }
    }
  }
  function refreshViewer() {
    for (const row of list.children) syncViewer.get(row)?.();
    // Quoted posts can survive an account change, too. Release any
    // previous viewer's nickname before the next profile read.
    for (const badge of panel.querySelectorAll(".source .id-person")) {
      const actor=people?.badgeOwner(badge);
      badge.replaceWith(actor && byline(actor) || "Member");
    }
  }
  function card(item) {
    const row = element("li",null,{id:item.id,"data-seq":item.seq});
    messagesForRow.set(row, item);
    const stamp = element("div", null, {class:"stamp"});
    const date = new Date(item.created);
    const author = element("strong");
    stamp.append(author,
      element("time", chat ? date.toLocaleTimeString(undefined,{hour:"numeric",minute:"2-digit"}) : date.toLocaleString(), {datetime:date.toISOString(),title:date.toLocaleString()}),
      element("small", item.id.slice(-9), {title:item.id}));
    if (item.replyTo) {
      const parent = button(parentFallback, () => {
        const target = root.getElementById(item.replyTo);
        if (target) {
          target.tabIndex = -1;
          target.focus();
          target.scrollIntoView({block:"nearest"});
        } else changeView(item.replyTo);
      });
      parent.title = parentFallback;
      replyLinkForRow.set(row, parent);
      stamp.append(parent);
    }
    row.append(stamp);
    enrich(row,item,conversationURL,contentURL,viewerOptions,byline);
    // Resolve citations from real publication records on demand. A pack
    // containing a self-declared quote edge cannot manufacture a backlink.
    if (item.hasForumQuotes) {
      const mentions = element("details",null,{class:"link-tools"});
      const more = button("Show more",()=>references(cursor));
      const note = element("p",null,{role:"status"});
      let cursor, loading = false, loaded = false;
      async function references(before) {
        if (loading) return;
        loading = more.disabled = true;
        note.textContent = "Loading quotes…";
        try {
          const page = await request(room,{room:"forum",quoting:item.id,limit:5,...(before ? {before} : {})});
          for (const source of page.items) note.before(preview(source,conversationURL,contentURL,byline));
          cursor = page.next;
          loaded = true;
          more.hidden = !cursor;
          note.textContent = "";
        } catch (error) { note.textContent = error.message; }
        finally { loading = more.disabled = false; }
      }
      more.hidden = true;
      mentions.append(element("summary","Quoted in Forum"),note,more);
      mentions.ontoggle = () => { if (mentions.open && !loaded) references(); };
      row.append(mentions);
    }
    if (typeof item.text === "string") {
      if (!chat || !item.image || item.text!=="Picture") row.append(message(item,item.text));
    }
    else if (item.object.kind === "file" && item.object.format === "text") {
      const view = button("Read full message", async () => {
        if (!guard()) return;
        view.disabled = true;
        try { view.replaceWith(message(item,await readMessage(item,(url,opts)=>fetch(url,{...opts,signal})))); }
        catch (error) { status.textContent = error.message; view.disabled = false; }
      });
      row.append(view);
    } else if (item.object.kind === "file" || item.object.kind === "pack") {
      const pack = item.object.kind === "pack";
      const link = element("a",(pack ? "Open graph · " : "Download · ") + item.object.label +
        " (" + item.object.size.toLocaleString() + " bytes)",{href:contentURL(item)});
      if (!pack) link.download = "";
      row.append(link);
    } else row.append(element("p",item.object.relation + " → " + short(item.object.to)));
    let respond;
    if (room !== "connections") {
      const actions = element("div",null,{class:"tools actions"});
      respond = button("Reply", () => setReply(item));
      actions.append(respond);
      const inCurrentThread = thread !== null && (thread === item.id || !item.hasReplies);
      if (!inCurrentThread && (forum || item.hasReplies)) {
        actions.append(button(item.hasReplies ? "View replies" : "Open thread",()=>changeView(item.id)));
      }
      actions.append(element("a","Post link",{href:conversationURL(room,item.id,forum,item.target)}));
      row.append(actions);
    }
    if (forum && thread === null && item.hasReplies) {
      const previewBox = element("details", null, {class:"thread-preview"});
      const previewList = element("ol", null, {class:"thread-preview-list"});
      const previewNote = element("small", "", {role:"status"});
      let previewLoaded = false, previewLoading = false;
      previewBox.append(element("summary", "Preview replies"), previewNote, previewList);
      previewBox.ontoggle = async () => {
        if (!previewBox.open || previewLoaded || previewLoading) return;
        previewLoading = true;
        previewNote.textContent = "Loading replies…";
        try {
          const replyPage = await request(room, {thread: item.id, limit: 12});
          const seenIds = new Set([item.id]);
          const nested = collectNestedReplies(replyPage.items, item.id, seenIds, 3);
          const nodes = nested.map(({item: child, depth, cycle, refId}) => {
            const li = element("li", null, {class:"thread-preview-item"});
            li.style.setProperty("--depth", String(depth));
            if (cycle) {
              li.append(element("span", "↩ Already shown above (" + short(refId) + ")", {class:"cycle-anchor"}));
            } else {
              const snippet = formatReplyPreviewText(child.text || "");
              li.append(element("strong", child.actor === viewer ? "You" : short(child.actor)), " · ", snippet || "(attachment)");
            }
            return li;
          });
          previewList.replaceChildren(...nodes);
          previewNote.textContent = nodes.length ? "" : "No replies yet.";
          previewLoaded = true;
        } catch (err) {
          previewNote.textContent = err.message;
        } finally {
          previewLoading = false;
        }
      };
      row.append(previewBox);
    }
    if (reader && forum && topics && thread===null && !item.replyTo) {
      row.classList.add("topic-summary");
      const title=row.querySelector(".post-body > h3");
      const excerpt=row.querySelector(".post-body > p")?.textContent.trim();
      const subject=title?.textContent || excerpt?.split("\n")[0]?.slice(0,96) ||
        (item.image ? "Picture" : item.object?.label || "Discussion");
      const open=button(subject,()=>changeView(item.id));
      open.className="topic-open";
      open.dir="auto";
      const heading=element("h3");
      heading.append(open);
      title?.remove();
      if (!title && subject===excerpt) row.querySelector(".post-body > p").hidden=true;
      const group=element("a",sectionName(item.category||"-"),{class:"topic-section",href:directoryLink(room,true,item.category||"-")});
      row.querySelector(":scope > .tag")?.remove();
      row.prepend(group,heading);
      const actions=row.querySelector(":scope > .actions");
      actions.before(stamp);
    }
    const related = element("div",null,{class:"tools related"});
    addLinks(related,item.id);
    const objects=objectTools(item,{guard,signal});
    if (reader) {
      const actions=row.querySelector(":scope > .actions");
      const more=element("details",null,{class:"chat-more"});
      const bar=element("div",null,{class:"tools"});
      bar.append(...Array.from(actions.children).filter(el=>el!==respond && (chat || el.tagName==="A")));
      more.append(element("summary","More"),bar,related,objects);
      const preview=row.querySelector(":scope > .thread-preview");
      if(preview)more.append(preview);
      actions.append(more);
    } else row.append(related,objects);
    let person;
    const identify = () => {
      row.classList.toggle("mine",item.actor===viewer);
      author.textContent = item.actor === viewer ? "You" : short(item.actor);
      // Keep the original attribution node across empty polls. For others
      // the button already announces the stable ID, so show it only once.
      person?.remove();
      person = byline(item.actor);
      author.hidden = !!person && item.actor !== viewer;
      if (person) author.after(person);
      if (respond) respond.hidden = !viewer;
    };
    identify();
    syncViewer.set(row,identify);
    return row;
  }

  function lock(value) {
    busy = value;
    discard.disabled = insert.disabled = refresh.disabled = home.disabled = activity.disabled = older.disabled = send.disabled = title.disabled = cancel.disabled = value;
    if (chat) input.readOnly=value;
    else input.disabled=value;
    for (const parent of [list, filter.box, extra.box, quotation])
      for (const control of parent.querySelectorAll("button,input")) control.disabled = value;
  }

  let poll, updates, readError, transport, dirty = false, needsPage = false;
  function invalidate() {
    if (busy) dirty=true;
    else updates.invalidate();
  }
  function readFailure(error) {
    if (android && !navigator.onLine && (error instanceof TypeError || error.message==="Background read timed out")) {
      reachable = false;
      transport?.sync();
      return "Could not reach #"+room+". Check your connection and tap Refresh to retry.";
    }
    return error.message;
  }
  async function load(before, publish = false, readSignal) {
    if (busy || signal.aborted) return;
    if (publish && android && !navigator.onLine && !reachable) {
      status.textContent = "Tap Refresh to reconnect before sending. Your draft has not been sent.";
      return;
    }
    const automatic = !!readSignal;
    const incremental = automatic && !needsPage;
    if (!automatic) {
      updates?.defer();
      needsPage = false;
    }
    let cursor = incremental && (chat ? list.lastElementChild : list.firstElementChild)?.dataset.seq;
    const refocus = chat && publish && root.activeElement===input;
    if (incremental && (poll || !contextLoaded)) return;
    // Polls may never consume a tap on Send or replace a newer response.
    const ticket = automatic ? Symbol() : null;
    poll = ticket;
    if (!automatic) lock(true);
    let posted = false;
    try {
      if (thread !== null && !graphId.test(thread)) throw new Error("Invalid post link. Return to the room to browse.");
      await resolveContext(readSignal);
      if (publish) {
        const text = draftText(replyTo);
        if (needsImage) {
          extra.box.open=true;
          throw new Error("Reattach the missing image or choose Remove image.");
        }
        const fields = {viewer,...await extra.fields()};
        if(!replyTo&&section&&section!=="-")fields.category=section;
        // Keep the original delivery identity only when the same picture
        // is supplied again. No filename, bytes or image ID touch storage.
        if (fields.imageData || fields.image) {
          const pixels = new TextEncoder().encode(fields.imageData || fields.image);
          const hash = await crypto.subtle.digest("SHA-256",pixels);
          const current = Array.from(new Uint8Array(hash),b=>b.toString(16).padStart(2,"0")).join("");
          if (pending && current===imageHash) Object.assign(pending,fields);
          imageHash=current;
        }
        if (target) fields.target = target;
        if (!replyTo && quote) fields.quote = quote;
        pending = postDraft(room, text, replyTo, pending, fields);
        status.textContent = "Publishing…";
        persist();
        const queueKey = "id.launchpad.outbox.v1";
        try {
          await request(room, null, pending);
        } catch (sendError) {
          if (!sendError?.status && !pending.imageData && !pending.image) {
            const queued = JSON.parse(localStorage.getItem(queueKey) || "[]");
            if (!Array.isArray(queued)) throw Error("Could not read queued posts. Keep your draft and retry online.");
            const items = queued.filter(x => !(x?.kind === "public" && x.room === room && x.viewer === pending.viewer && x.payload?.nonce === pending.nonce));
            if (items.length >= 20) throw Error("Offline queue full. Keep your draft and retry online.");
            items.push({ kind: "public", room, viewer: pending.viewer ?? null, payload: pending, queuedAt: Date.now() });
            localStorage.setItem(queueKey, JSON.stringify(items));
            pending = undefined;
            drafts?.select();
            input.value = title.value = "";
            extra.restore(null,section);
            needsImage = false;
            imageHash = undefined;
            persist();
            status.textContent = "Offline — queued post to retry automatically when online.";
            return;
          }
          throw sendError;
        }
        if (chat && !Object.keys(filter.values).length && (!thread || replyTo===thread))
          cursor=list.lastElementChild?.dataset.seq;
        filter.clear();
        pending = undefined;
        drafts?.select();
        input.value = title.value = "";
        extra.restore(null,section);
        needsImage=false;
        imageHash=undefined;
        persist();
        if (!replyTo && quote) removeQuote();
        if (replyTo && (thread || forum) && !(chat && replyTo===thread)) {
          thread = replyTo;
          composer.hidden = true;
          older.hidden = true;
          if (chat) timeline.clear(); else list.replaceChildren();
        } else if (!replyTo && thread) {
          thread = null;
          if (chat) timeline.clear(); else list.replaceChildren();
        }
        describeView();
        setReply(null,false);
        posted = true;
      }
      if (viewer && (typeof navigator !== "object" || navigator.onLine !== false)) {
        try {
          const allQueued = JSON.parse(localStorage.getItem("id.launchpad.outbox.v1") || "[]");
          if (Array.isArray(allQueued)) {
            const matching = allQueued.filter(x => x?.kind === "public" && x.room === room && x.viewer === viewer);
            if (matching.length) {
              const dropped = new Set();
              for (const entry of matching) {
                try {
                  await request(room, null, entry.payload);
                  dropped.add(entry);
                  posted = true;
                } catch (flushErr) {
                  if (flushErr?.status && flushErr.status >= 400 && flushErr.status < 500 && flushErr.status !== 401 && flushErr.status !== 408 && flushErr.status !== 429 && !flushErr?.accountChanged) dropped.add(entry);
                  else break;
                }
              }
              if (dropped.size) {
                const droppedKeys = new Set([...dropped].map(x =>
                  x?.payload?.nonce ? `n:${x.room}:${x.viewer}:${x.payload.nonce}` : `j:${JSON.stringify(x)}`
                ));
                const latest = JSON.parse(localStorage.getItem("id.launchpad.outbox.v1") || "[]");
                if (!Array.isArray(latest)) throw Error("Invalid offline queue.");
                const base = latest;
                localStorage.setItem("id.launchpad.outbox.v1", JSON.stringify(
                  base.filter(x => {
                    const key = x?.payload?.nonce ? `n:${x.room}:${x.viewer}:${x.payload.nonce}` : `j:${JSON.stringify(x)}`;
                    return !droppedKeys.has(key);
                  }),
                ));
              }
            }
          }
        } catch {}
      }
      if (posted) index?.reload();
      if (!incremental) status.textContent = chat ? "Loading messages…" : "Reading posts…";
      const filters = thread ? {thread} : topics ? {topics:1} : {};
      if (target) filters.target = target;
      if (!thread) {
        Object.assign(filters,filter.values);
        if(section==="-")filters.unfiled=1;
        else if(section)filters.category=section;
      }
      filter.box.hidden = !!thread;
      if (before != null) filters.before = before;
      if (cursor) filters.after = cursor;
      if (readSignal?.aborted) return;
      const page = await roomRequest(guard,readSignal ?? signal,room,filters);
      if (automatic && (ticket !== poll || readSignal.aborted || !canRead() || (incremental && needsPage))) return;
      if (!guard()) return;
      if (android) {
        reachable = true;
        transport?.sync();
      }
      needsPage = false;
      if (readError && status.textContent === readError) status.textContent = "";
      readError = undefined;
      // A different tab can change the account between two room reads.
      // Drop both the active composer and drafts parked under other replies
      // before making the refreshed room interactive again.
      const first = viewer === undefined;
      const changed = !first && viewer !== page.viewer;
      const discarded = changed && forgetAccount();
      viewer = page.viewer;
      if ((first || changed) && viewer && room!=="connections") {
        drafts=openDrafts();
        const active=drafts.active();
        const saved=active && page.items.find(item=>item.id===active);
        setReply(saved || page.parent || null,false,true);
      }
      if (changed) refreshViewer();
      await peopleReady;
      nameHint.hidden = !viewer || !peopleEnabled();
      if (peopleButton) peopleButton.hidden=nameHint.hidden;
      // An alias can change without a new message. Revalidate active
      // labels without replacing posts, expanding drafts or moving focus.
      if ((changed || incremental) && peopleEnabled()) people.refreshPeople();
      const notice = discarded ? "Account changed. Unsent drafts were cleared." : "";
      login.hidden = !!viewer;
      composer.hidden = !viewer || room === "connections";
      if (chat) {
        if (cursor && !page.items.length && !changed && !posted) return;
        const rows=page.items.map(card);
        if (posted) getSharedAudio().play("send");
        else if (cursor && page.items.some(item=>item.actor!==viewer)) getSharedAudio().play("message");
        if (cursor) {
          const pruned=timeline.append(rows,thread,posted);
          if (pruned) next=pruned;
          // A burst larger than one page must not skip the oldest unseen
          // events. Each read advances the cursor and yields to the pool.
          if (page.next!=null && rows.length) invalidate();
        } else {
          if (before!=null) timeline.previous(rows,thread);
          else {
            timeline.install(rows,page.parent && card(page.parent));
            if (page.parent && !replyTo && !posted) setReply(page.parent,false);
          }
          next=page.next;
        }
        older.hidden=next==null;
        if (notice || posted || !pending) status.textContent=notice || (posted ? "Posted publicly." :
          list.childElementCount ? "" : viewer ? "Send the first message." : "No messages yet.");
        return;
      }
      const inThread = thread !== null;
      const ordered = inThread
        ? orderThreadItems(page.items, before == null ? page.parent : null, true)
        : page.items;
      let rows;
      if (inThread) {
        const rootId = page.parent?.id ?? thread;
        const seenIds = new Set();
        const nested = collectNestedReplies(
          before == null && page.parent ? ordered.slice(1) : ordered,
          rootId,
          seenIds,
          4,
        );
        rows = [];
        if (before == null && page.parent) {
          rows.push(card(page.parent));
          if (!replyTo && !posted) setReply(page.parent,false);
        }
        for (const {item: entry, depth, cycle, refId} of nested) {
          if (cycle) {
            const anchor = element("li", null, {class:"thread-reply-nested"});
            anchor.style.setProperty("--depth", String(depth));
            anchor.append(element("span", "↩ Already shown above (" + short(refId) + ")", {class:"cycle-anchor"}));
            rows.push(anchor);
          } else {
            const node = card(entry);
            node.classList.add("thread-reply-nested");
            node.style.setProperty("--depth", String(depth));
            rows.push(node);
          }
        }
      } else {
        rows = ordered.map(card);
      }
      if (posted) getSharedAudio().play("send");
      else if (cursor && page.items.some(item=>item.actor!==viewer)) getSharedAudio().play("message");
      if (cursor) {
        if (!rows.length && !changed) return;
        // Include no gaps if more than a page arrived while away. The
        // existing timeline is still intact until the reader refreshes.
        if (page.next != null) {
          status.textContent = [notice, "New messages available. Refresh to see the latest."].filter(Boolean).join(" ");
          return;
        }
        if (inThread) {
          list.append(...rows);
        } else {
          list.prepend(...rows.reverse());
          while (list.childElementCount > 25) {
            list.lastElementChild.remove();
            next = Number(list.lastElementChild.dataset.seq);
          }
          list.scrollTop = 0;
        }
        older.hidden = next == null;
        status.textContent = notice;
        return;
      }
      if (before == null) {
        if (!inThread && page.parent) {
          rows.unshift(card(page.parent));
          if (!replyTo && !posted) setReply(page.parent,false);
        }
        list.replaceChildren(...rows);
        list.scrollTop = 0;
      } else if (inThread) {
        const anchor = list.firstElementChild?.id === (page.parent?.id ?? thread)
          ? list.firstElementChild : null;
        if (anchor) anchor.after(...rows);
        else list.prepend(...rows);
      } else list.append(...rows);
      browsingHistory = before != null;
      next = page.next;
      older.hidden = next == null;
      status.textContent = notice || (posted ? "Posted publicly." : list.children.length ? "" :
        viewer ? "No posts yet. Start the conversation." : "No posts yet.");
    } catch (error) {
      if (automatic) throw error;
      if (error.accountChanged) {
        forgetAccount();
        viewer=null;
        nameHint.hidden=true;
        if (peopleButton) peopleButton.hidden=true;
        login.hidden=false;
        composer.hidden=true;
        refreshViewer();
      } else if (pending) describeDraft("Delivery unconfirmed. Send again to retry.");
      status.textContent = (posted ? "Posted publicly. Refresh to see your post. " : "") +
        (publish && !posted ? error.message : readFailure(error));
    } finally {
      refreshReplyLinks();
      if (!automatic) {
        lock(false);
        if (refocus && !composer.hidden) input.focus({preventScroll:true});
        if (dirty) { dirty=false; updates.invalidate(); }
      }
      else if (ticket === poll) poll = null;
    }
  }
  composer.onsubmit = event => {
    event.preventDefault();
    if (viewer && !composer.hidden) load(undefined, true);
  };
  // The native toggle event also fires when the script opens a panel.
  // Queue automatic mounts together. A later click is an explicit action.
  const opening = !!embed || primary || room === "chat" || room === "forum";
  let initialToggle = opening;
  panel.ontoggle = () => {
    transport?.sync();
    if (!panel.open) updates.defer();
    else if (!initialToggle) load();
    initialToggle = false;
  };
  needsPage = panel.open = opening;
  // Refresh the session on return from Launchpad sign-in in another tab.
  let signingIn = false;
  login.onclick = () => { signingIn = true; };
  function resume() {
    if (!document.hidden && panel.open && peopleEnabled()) people.refreshPeople();
    if (signingIn && !document.hidden && panel.open && !busy) {
      signingIn = false;
      load();
    }
  }
  window.addEventListener("focus",resume,{signal});
  window.addEventListener("online",()=>{
    if (!panel.open) return;
    // A foreground reload replaces the log with only the newest page.
    // Resume from the last visible sequence instead, including when a
    // foreground request is still holding the reader lock.
    if (chat && contextLoaded) invalidate();
    else if (!busy) load();
  },{signal});
  document.addEventListener("visibilitychange",resume,{signal});
  // Recheck the publisher when coming back to an unfinished message.
  // A page restored by the browser must not flash the previous user's text.
  const concealDraft = () => {
    if (viewer && (input.value || title.value || extra.dirty || needsImage)) {
      composer.hidden = true;
      needsPage = true;
    }
  };
  window.addEventListener("pagehide",concealDraft,{signal});
  window.addEventListener("pageshow",event=>{
    if (event.persisted && panel.open) needsPage = true;
  },{signal});
  document.addEventListener("visibilitychange",()=>{ if (document.hidden) concealDraft(); },{signal});
  // Incremental Chat reads never replace the composer. Other embedded
  // surfaces keep their original, conservative refresh policy.
  function canRead() {
    if (busy || signal.aborted || !panel.open || document.hidden || !guard() || host.closest("[hidden]")) return false;
    return needsPage || chat || (!forum && (room === "chat" || primary || !!embed) &&
      contextLoaded && thread === null && !root.activeElement && !browsingHistory && !replyTo &&
      !pending && !input.value && !title.value && !extra.dirty && list.scrollTop === 0);
  }
  // Keep background watchers paused on an offline hint. The one foreground
  // WebView room instead uses its GET as the probe, with the same timeouts,
  // cancellation and backoff. Never enqueue a write on reconnect.
  function watchRoom(options) {
    if (!android) return watchReads(options);
    const pool = createReadPool({concurrency:1,capacity:1});
    let away = false;
    const sync = () => pool.pause(away || document.hidden);
    window.addEventListener("pagehide",()=>{ away=true; sync(); },{signal});
    window.addEventListener("pageshow",()=>{ away=false; sync(); },{signal});
    document.addEventListener("visibilitychange",sync,{signal});
    window.addEventListener("offline",()=>{ reachable=false; updates.invalidate(); },{signal});
    window.addEventListener("online",()=>updates.invalidate(),{signal});
    sync();
    return pool.watch(options);
  }
  updates = watchRoom({
    interval:chat ? 24000 : 30000, minSpacing:chat ? 180 : 1000,
    immediate:opening, signal, enabled:canRead,
    read:reader=>load(null,false,reader),
    onError:error=>{ if (canRead()) status.textContent = readError = readFailure(error); },
  });
  if (chat && !contextError) {
    transport=followChat({room,badge,invalidate,signal,
      enabled:()=>panel.open && !document.hidden && !host.closest("[hidden]") && guard() &&
        (!android || navigator.onLine || reachable)});
  }
  if (embed && host.parentElement) {
    // A tab switch in the host app can reveal an initially hidden room.
    // Keep the draft and viewer attached while its pane is hidden.
    const pane = host.parentElement;
    const visibility = new MutationObserver(()=>{
      if (pane.hidden) updates.defer();
      else updates.invalidate();
    });
    visibility.observe(pane,{attributes:true,attributeFilter:["hidden"]});
    signal.addEventListener("abort",()=>visibility.disconnect(),{once:true});
  }
}

// Importing this module from an embedded app never mounts a second room.
export function pageConnected() {
  try {
    let frame=window;
    while (true) {
      const url=new URL(frame.location.href);
      if (!frame.navigator.onLine || url.origin!==location.origin || hasOverride(url.searchParams)) return false;
      if (frame===frame.parent) return true;
      frame=frame.parent;
    }
  } catch { return false; }
}

if (typeof document !== "undefined" && document.querySelector('script[src="/try/community/panel.mjs"]')) {
  const room = defaultRoom(new URL(location.href), document.body.dataset.graphRoom);
  if (room) {
    (async () => {
      if (primaryRoom(new URL(location.href)) && window===window.top && document.body.dataset.privateSaves==="device")
        await import("/try/store/device-id.mjs").then(m=>m.openDeviceSession()).catch(()=>false);
      startFollowing({guard:pageConnected});
      mount(room);
    })();
  }
}
