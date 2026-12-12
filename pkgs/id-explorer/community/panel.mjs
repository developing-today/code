// Public Launchpad injects this module only into its hosted examples. The room
// lives outside the guest app. Its dedicated composer is the only write path.
// App commands, local files, records and explicit peer targets never enter it.
import { hasOverride } from "./target.mjs";

const api = "/try/graph/api";
const validRoom = /^[a-z0-9][a-z0-9_-]{0,47}$/;

export function defaultRoom(url, fallback, online = true) {
  if (!online || !["http:", "https:"].includes(url.protocol) || hasOverride(url.searchParams)) return null;
  const app = url.searchParams.get("app") ??
    (fallback === "platforms" ? url.searchParams.get("id") : null);
  const name = url.searchParams.get("room") ?? (app === "irc" ? "chat" :
    app === "phpbb" ? "forum" : app ?? fallback ?? "general");
  // Invalid explicit destinations must never silently redirect to the lobby.
  return validRoom.test(name) ? name : null;
}

export function postDraft(room, text, replyTo, pending) {
  if (!validRoom.test(room) || !text.trim()) throw new Error("Write a message before posting.");
  if (new TextEncoder().encode(text).length > 32768) throw new Error("Keep your message within 32 KiB of UTF-8 text.");
  if (pending && room === pending.room && text === pending.text && replyTo === pending.replyTo) return pending;
  return {room, text, replyTo, nonce:crypto.randomUUID()};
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
  return id.length > 22 ? id.slice(0,7) + "…" + id.slice(-9) : id;
}

async function request(room, before, post) {
  if (room !== defaultRoom(new URL(location.href), document.body.dataset.graphRoom, navigator.onLine)) {
    throw new Error("Public room disconnected.");
  }
  const params = new URLSearchParams({room});
  if (before != null) params.set("before", before);
  const response = await fetch(post ? api : api+"?"+params, {
    ...(post ? {method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify(post)} : {}),
    cache:"no-store", redirect:"error", credentials:"same-origin", referrerPolicy:"no-referrer",
  });
  const data = await response.json();
  if (!response.ok) throw new Error(data.error || "Unable to reach the public room.");
  return data;
}

// The public room is the primary interface for social examples. Keep
// local Roc inputs separate even if the guest finishes loading first.
export function primaryRoom(url) {
  return ["irc","phpbb"].includes(url.searchParams.get("app")) && defaultRoom(url) !== null;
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

function mount(room) {
  const host = document.querySelector("[data-public-room]") || document.createElement("aside");
  if (!host.isConnected) (document.querySelector("main") || document.body).append(host);
  const primary = host.hasAttribute("data-public-room") && primaryRoom(new URL(location.href));
  if (primary) {
    const local = document.getElementById("status");
    local.before(host, element("h2","Local demo"));
    host.dataset.primary = "true";
  }
  const root = host.attachShadow({mode:"open"});
  // Keep example shortcuts from consuming text typed in the composer.
  root.addEventListener("keydown", event => event.stopPropagation());
  const panel = element("details");
  root.append(element("link",null,{rel:"stylesheet",href:"/try/community/panel.css"}),panel);
  const summary = element("summary", room === "connections" ? "Browse public collections" : "Public discussion · #" + room);
  const status = element("p", "", {role:"status"});
  const list = element("ol", null, {"aria-label":"Newest posts first"});
  const refresh = button("Latest", () => load());
  const older = button("Older posts", () => load(next));
  if (room !== "connections") {
    const links = element("nav",null,{class:"tools","aria-label":"Public rooms"});
    for (const [name, app] of [["Chat","irc"],["Forum","phpbb"]]) {
      if (room !== name.toLowerCase()) links.append(element("a",name,{href:"/try/player/?app="+app,target:"_blank",rel:"noopener"}));
    }
    links.append(element("a","Connections",{href:"/try/graph/",target:"_blank",rel:"noopener"}));
    panel.append(summary,links);
  }
  const login = element("a", "Sign in at Launchpad to post", {href:"/try/store/",target:"_blank",rel:"noopener"});
  const composer = element("form");
  const title = element("input", null, {maxlength:120, placeholder:"Topic title (optional)", "aria-label":"Topic title"});
  const input = element("textarea", null, {rows:2, required:"", maxlength:32768,
    "aria-label":"Message to everyone in #"+room, placeholder:"Write a public message…"});
  const send = element("button","Post publicly",{type:"submit"});
  const reply = element("span");
  const cancel = button("Cancel reply", () => setReply());
  composer.append(reply, cancel, title, input, send);
  login.hidden = composer.hidden = older.hidden = true;
  const tools = element("div", null, {class:"tools"});
  tools.append(refresh, login);
  if (!summary.isConnected) panel.append(summary);
  panel.append(element("p",room === "connections" ? "Open a collection to review its ID before importing." : "Anyone can read these posts. Only messages you post here are shared."),
    tools, composer, status, list, older);
  let viewer, next, replyTo, pending, busy = false, browsingHistory = false;

  function setReply(item) {
    replyTo = item?.id;
    cancel.hidden = !item;
    title.hidden = room !== "forum" || !!item;
    input.placeholder = item ? "Write a public reply…" : room === "forum" ? "Start a public discussion…" : "Write a public message…";
    send.textContent = item ? "Reply publicly" : room === "forum" ? "Post public topic" : "Post publicly";
    reply.textContent = item ? "Replying to " + short(item.actor) + " · " + item.id.slice(-9) : "";
    if (item) input.focus();
  }
  setReply();

  function message(item, text) {
    const section = element("div");
    const split = text.indexOf("\n\n");
    if (room === "forum" && !item.replyTo && split > 0 && split <= 120 && !text.slice(0,split).includes("\n")) {
      section.append(element("h3",text.slice(0,split),{dir:"auto"}));
      text = text.slice(split+2);
    }
    section.append(element("p",text,{dir:"auto"}));
    return section;
  }

  function card(item) {
    const row = element("li",null,{id:item.id});
    const stamp = element("div", null, {class:"stamp"});
    const date = new Date(item.created);
    stamp.append(element("strong", item.actor === viewer ? "You" : short(item.actor), {title:item.actor}),
      element("time", date.toLocaleString(), {datetime:date.toISOString()}),
      element("small", item.id.slice(-9), {title:item.id}));
    if (item.replyTo) {
      const parent = button("↳ " + item.replyTo.slice(-9), () => {
        const target = root.getElementById(item.replyTo);
        if (target) {
          target.tabIndex = -1;
          target.focus();
          target.scrollIntoView({block:"nearest"});
        } else status.textContent = "Load older posts to find the original message.";
      });
      parent.title = "Go to original message";
      stamp.append(parent);
    }
    row.append(stamp);
    if (typeof item.text === "string") row.append(message(item,item.text));
    else if (item.object.kind === "file" && item.object.format === "text") {
      const view = button("Read full message", async () => {
        if (room !== defaultRoom(new URL(location.href),document.body.dataset.graphRoom,navigator.onLine)) return;
        view.disabled = true;
        try { view.replaceWith(message(item,await readMessage(item))); }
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
    if (viewer && room !== "connections") row.append(button("Reply", () => setReply(item)));
    return row;
  }

  function lock(value) {
    busy = value;
    refresh.disabled = older.disabled = send.disabled = title.disabled = input.disabled = cancel.disabled = value;
    for (const button of list.querySelectorAll("button")) button.disabled = value;
  }

  async function load(before, publish = false) {
    if (busy) return;
    lock(true);
    let posted = false;
    try {
      if (publish) {
        pending = postDraft(room, postText(room,title.value,input.value,replyTo), replyTo, pending);
        status.textContent = "Publishing…";
        await request(room, null, pending);
        pending = undefined;
        input.value = "";
        if (!replyTo) title.value = "";
        setReply();
        posted = true;
      }
      status.textContent = "Reading posts…";
      const page = await request(room, before);
      viewer = page.viewer;
      login.hidden = !!viewer;
      composer.hidden = !viewer || room === "connections";
      const rows = page.items.map(card);
      if (before == null) {
        list.replaceChildren(...rows);
        list.scrollTop = 0;
      } else list.append(...rows);
      browsingHistory = before != null;
      next = page.next;
      older.hidden = next == null;
      status.textContent = posted ? "Posted publicly." : list.children.length ? "" : "No posts yet.";
    } catch (error) {
      status.textContent = (posted ? "Posted publicly. Refresh to see your post. " : "") + error.message;
    } finally {
      lock(false);
    }
  }
  composer.onsubmit = event => {
    event.preventDefault();
    load(undefined, true);
  };
  panel.ontoggle = () => { if (panel.open) load(); };
  panel.open = primary || room === "chat" || room === "forum";
  // Refresh the session on return from Launchpad sign-in in another tab.
  let signingIn = false;
  login.onclick = () => { signingIn = true; };
  window.addEventListener("focus", () => {
    if (signingIn && panel.open && !busy) {
      signingIn = false;
      load();
    }
  });
  // Only follow an active chat at the latest page. Never interrupt composition,
  // a selected reply, retries or someone reading the history.
  if (room === "chat") setInterval(() => {
    if (panel.open && !document.hidden && navigator.onLine && !root.activeElement &&
        !browsingHistory && !replyTo && !pending && !input.value && list.scrollTop === 0) load();
  }, 30000);
}

if (typeof document !== "undefined") {
  const room = defaultRoom(new URL(location.href), document.body.dataset.graphRoom, navigator.onLine);
  if (room) mount(room);
}
