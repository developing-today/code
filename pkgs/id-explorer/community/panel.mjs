// Public Launchpad injects this module only into its hosted examples. The room
// lives outside the guest app. Its dedicated composer is the only write path.
// App commands, local files, records and explicit peer targets never enter it.
import { followTools, objectTools, startFollowing } from "./follow.mjs";
import { groupPanel } from "./circles.mjs";
import { graphId, readContext, normalizeTarget } from "./discussion.mjs";
import { addLinks, attachments, enrich, filters as makeFilters, linkTools, preview, targetInfo } from "./linked.mjs";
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
  return id.length > 22 ? id.slice(0,7) + "…" + id.slice(-9) : id;
}

const validPost = /^content\/raw-blake3-256\.[0-9a-f]{64}$/;

// Build share links from allowlisted fields. Never include local state,
// destination settings or other query parameters from a containing app.
export function conversationURL(room, id, forum = room === "forum", target) {
  if (!validRoom.test(room) || !validPost.test(id)) throw new Error("Invalid conversation.");
  const params = new URLSearchParams({app:forum ? "phpbb" : "irc",room,thread:id});
  if (room === "links" && target) params.set("target",normalizeTarget(target));
  return "/try/player/?" + params;
}

async function roomRequest(guard, signal, room, filters, post) {
  if (!guard()) {
    throw new Error("Public room disconnected.");
  }
  const params = new URLSearchParams({details:"1",...(filters?.id ? {} : {room}),...filters});
  const response = await fetch(post ? api : api+"?"+params, {
    ...(post ? {method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify(post)} : {}),
    signal, cache:"no-store", redirect:"error", credentials:"same-origin", referrerPolicy:"no-referrer",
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
  const guard = embed?.guard || (() => room === defaultRoom(new URL(location.href),
    document.body.dataset.graphRoom,navigator.onLine) && pageConnected());
  const request = (room,filters,post) => roomRequest(guard,signal,room,filters,post);
  const host = embed?.host || document.querySelector("[data-public-room]") || document.createElement("aside");
  if (!host.isConnected) (document.querySelector("main") || document.body).append(host);
  const primary = !embed && host.hasAttribute("data-public-room") && primaryRoom(new URL(location.href));
  if (primary) {
    const local = document.getElementById("status");
    local.before(host, element("h2","Local demo"));
    host.dataset.primary = "true";
  }
  const root = host.attachShadow({mode:"open"});
  // Keep example shortcuts from consuming text typed in the composer.
  root.addEventListener("keydown", event => event.stopPropagation());
  const panel = element("details");
  root.append(element("link",null,{rel:"stylesheet",href:"/try/community/panel.css"}),
    element("link",null,{rel:"stylesheet",href:"/try/community/follow.css"}),panel);
  const summary = element("summary", room === "connections" ? "Browse public collections" : "Public discussion · #" + room);
  const status = element("p", "", {role:"status"});
  const list = element("ol", null, {"aria-label":"Newest posts first"});
  const forum = embed ? embed.mode==="forum" : room === "forum" || (room !== "connections" && new URL(location.href).searchParams.get("app") === "phpbb");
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
  const subject = target && targetInfo(target,forum);
  const quotation = element("section",null,{class:"quotation"});
  const extra = attachments();
  const filter = makeFilters(()=>changeView(null,topics));
  let contextLoaded = false;
  let thread = room !== "connections" && (primary || embed) ? initial : null;
  let topics = forum;
  const refresh = button("Refresh", () => load());
  const home = button(forum ? "Topics" : "All messages", () => changeView(null,forum));
  const activity = button("All posts", () => changeView(null,false));
  const heading = element("h3", null, {class:"context"});
  const drafts = new Map();
  const older = button("Older posts", () => load(next));
  if (room !== "connections") {
    const links = element("nav",null,{class:"tools","aria-label":"Public rooms"});
    for (const [name, app] of [["Chat","irc"],["Forum","phpbb"]]) {
      if (room !== name.toLowerCase()) links.append(element("a",name,{href:"/try/player/?app="+app,target:"_blank",rel:"noopener"}));
    }
    links.append(element("a","Connections",{href:"/try/graph/",target:"_blank",rel:"noopener"}));
    panel.append(summary,links);
  }
  const login = element("a", "Sign in at Launchpad to post", {href:"/try/store/?signin=1",target:"_blank",rel:"noopener"});
  const composer = element("form");
  const title = element("input", null, {maxlength:120, placeholder:"Topic title (optional)", "aria-label":"Topic title"});
  const input = element("textarea", null, {rows:2, required:"", maxlength:32768,
    "aria-label":"Message to everyone in #"+room, placeholder:"Write a public message…"});
  const send = element("button","Post publicly",{type:"submit"});
  const reply = element("span");
  const cancel = button("Cancel reply", () => {
    if (thread) changeView(null);
    else setReply();
  });
  composer.className = "public-composer";
  composer.append(quotation,reply,cancel,title,input,extra.box);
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
    input.focus();
  });
  if (!embed && deal && source) {
    const refreshDeal = () => { insert.hidden = deal.hidden; };
    new MutationObserver(refreshDeal).observe(deal,{attributes:true,attributeFilter:["hidden"]});
    refreshDeal();
    composer.append(insert);
  }
  composer.append(send);
  login.hidden = composer.hidden = older.hidden = true;
  const tools = element("div", null, {class:"tools"});
  tools.append(home,activity,refresh,login);
  if (!summary.isConnected) panel.append(summary);
  panel.append(element("p",room === "connections" ? "Open a collection to review its ID before importing." : "Anyone can read these posts. Only messages you post here are shared."),
    tools, heading, composer, status, list, older);
  if (subject) tools.before(subject);
  if (room !== "connections") tools.after(filter.box);
  const scope = () => {
    if (room==="connections" || contextError || (room==="links" && !target && !thread)) return null;
    const selected = {room};
    if (target) selected.target = target;
    if (thread) selected.thread = thread;
    else if (filter.values.category) selected.category = filter.values.category;
    return selected;
  };
  const saved = followTools({scope,guard,signal});
  (room==="connections" ? tools : filter.box).after(saved);
  if (!embed) {
    tools.before(linkTools(params.get("app") || document.body.dataset.graphRoom || "everyday",forum));
    root.append(groupPanel());
  }
  let viewer, next, replyTo, pending, busy = false, browsingHistory = false;

  function removeQuote() {
    quote = null;
    quotation.replaceChildren();
    const url = new URL(location.href);
    url.searchParams.delete("quote");
    history.replaceState(null,"",url);
  }

  // Only a public event can be quoted. Neither attribution nor preview text
  // comes from the URL. A broken destination never falls back to the lobby.
  async function resolveContext() {
    if (contextError) throw new Error(contextError);
    if (contextLoaded) return;
    if (quote || (target && graphId.test(target))) {
      const source = await request(room,{id:quote || target});
      if (quote) {
        if (!source.room) throw new Error("Only published posts can be quoted.");
        quotation.replaceChildren(element("strong","Quoting a public post"),
          preview(source,conversationURL,contentURL),button("Remove quote",removeQuote));
      } else {
        const obj = source.object;
        const detail = obj.label || obj.relation || obj.key;
        subject.append(element("p",detail ? obj.kind+" · "+detail : obj.kind));
        if (source.room) subject.append(preview(source,conversationURL,contentURL));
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
    home.setAttribute("aria-pressed",String(!thread && topics));
    activity.setAttribute("aria-pressed",String(!thread && !topics));
    heading.textContent = thread !== null ? "Conversation" : forum ? (topics ? "Topics" : "Latest activity") : "";
    list.setAttribute("aria-label", thread !== null ? "Original post and direct replies" : topics ? "Newest topics first" : "Newest posts first");
    older.textContent = thread !== null ? "Older replies" : topics ? "Older topics" : "Older posts";
  }
  describeView();

  // In-memory drafts belong to an exact reply target. Changing views must
  // not silently turn a room message into a reply or vice versa.
  function setReply(item, focus = true) {
    if (replyTo !== item?.id) {
      if (input.value || title.value || extra.dirty) drafts.set(replyTo,{text:input.value,title:title.value,pending,extra:extra.snapshot()});
      else drafts.delete(replyTo);
      const draft = drafts.get(item?.id);
      input.value = draft?.text ?? "";
      title.value = draft?.title ?? "";
      pending = draft?.pending;
      extra.restore(draft?.extra,item);
    }
    replyTo = item?.id;
    quotation.hidden = !!item;
    cancel.hidden = !item;
    title.hidden = !forum || !!item;
    input.placeholder = item ? "Write a public reply…" : forum ? "Start a public discussion…" : "Write a public message…";
    send.textContent = item ? "Reply publicly" : forum ? "Post public topic" : "Post publicly";
    reply.textContent = item ? "Replying to " + short(item.actor) + " · " + item.id.slice(-9) : "";
    if (item && focus) input.focus();
  }

  function changeView(target, showTopics = topics) {
    if (busy) return;
    thread = target;
    topics = showTopics;
    describeView();
    setReply(null,false);
    list.replaceChildren();
    next = null;
    older.hidden = composer.hidden = true;
    load();
    heading.scrollIntoView({block:"nearest"});
  }
  setReply();

  function message(item, text) {
    const section = element("div");
    const split = text.indexOf("\n\n");
    if (forum && !item.replyTo && split > 0 && split <= 120 && !text.slice(0,split).includes("\n")) {
      section.append(element("h3",text.slice(0,split),{dir:"auto"}));
      text = text.slice(split+2);
    }
    section.append(element("p",text,{dir:"auto"}));
    startingDeal(text,location.origin).then(link=>{
      if (link) section.append(element("a","Play " + link.name + " · same deal",{
        href:link.href, class:"challenge", target:"_blank", rel:"noopener noreferrer",
      }));
    }).catch(()=>{}); // The message remains readable if Midway is unavailable.
    return section;
  }

  // An incremental read may change the viewer without returning any rows.
  // Retain expanded messages and scroll position when updating existing cards.
  const syncViewer = new WeakMap();
  function card(item) {
    const row = element("li",null,{id:item.id,"data-seq":item.seq});
    const stamp = element("div", null, {class:"stamp"});
    const date = new Date(item.created);
    const author = element("strong", null, {title:item.actor});
    stamp.append(author,
      element("time", date.toLocaleString(), {datetime:date.toISOString()}),
      element("small", item.id.slice(-9), {title:item.id}));
    if (item.replyTo) {
      const parent = button("↳ " + item.replyTo.slice(-9), () => {
        const target = root.getElementById(item.replyTo);
        if (target) {
          target.tabIndex = -1;
          target.focus();
          target.scrollIntoView({block:"nearest"});
        } else changeView(item.replyTo);
      });
      parent.title = "Go to original message";
      stamp.append(parent);
    }
    row.append(stamp);
    enrich(row,item,conversationURL,contentURL);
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
          for (const source of page.items) note.before(preview(source,conversationURL,contentURL));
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
    if (typeof item.text === "string") row.append(message(item,item.text));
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
      if (thread !== item.id && (forum || item.hasReplies)) {
        actions.append(button(item.hasReplies ? "View replies" : "Open thread",()=>changeView(item.id)));
      }
      actions.append(element("a","Post link",{href:conversationURL(room,item.id,forum,item.target),target:"_blank",rel:"noopener noreferrer"}));
      row.append(actions);
    }
    const related = element("div",null,{class:"tools related"});
    addLinks(related,item.id);
    row.append(related,objectTools(item,{guard,signal}));
    const identify = () => {
      author.textContent = item.actor === viewer ? "You" : short(item.actor);
      if (respond) respond.hidden = !viewer;
    };
    identify();
    syncViewer.set(row,identify);
    return row;
  }

  function lock(value) {
    busy = value;
    insert.disabled = refresh.disabled = home.disabled = activity.disabled = older.disabled = send.disabled = title.disabled = input.disabled = cancel.disabled = value;
    for (const parent of [list, filter.box, extra.box, quotation])
      for (const control of parent.querySelectorAll("button,input")) control.disabled = value;
  }

  let poll;
  async function load(before, publish = false, incremental = false) {
    if (busy || signal.aborted) return;
    const cursor = incremental && list.firstElementChild?.dataset.seq;
    if (incremental && (poll || !contextLoaded)) return;
    // Polls may never consume a tap on Send or replace a newer response.
    const ticket = cursor ? Symbol() : null;
    poll = ticket;
    if (!cursor) lock(true);
    let posted = false;
    try {
      if (thread !== null && !validPost.test(thread)) throw new Error("Invalid post link. Return to the room to browse.");
      await resolveContext();
      if (publish) {
        const text = postText(forum ? "forum" : room,title.value,input.value,replyTo);
        const fields = {viewer,...await extra.fields()};
        if (target) fields.target = target;
        if (!replyTo && quote) fields.quote = quote;
        pending = postDraft(room, text, replyTo, pending, fields);
        status.textContent = "Publishing…";
        await request(room, null, pending);
        filter.clear();
        pending = undefined;
        drafts.delete(replyTo);
        input.value = title.value = "";
        extra.restore();
        if (!replyTo && quote) removeQuote();
        if (replyTo && (thread || forum)) {
          thread = replyTo;
          composer.hidden = true;
          older.hidden = true;
          list.replaceChildren();
        } else if (!replyTo && thread) {
          thread = null;
          list.replaceChildren();
        }
        describeView();
        setReply(null,false);
        posted = true;
      }
      if (!cursor) status.textContent = "Reading posts…";
      const filters = thread ? {thread} : topics ? {topics:1} : {};
      if (target) filters.target = target;
      if (!thread) Object.assign(filters,filter.values);
      filter.box.hidden = !!thread;
      if (before != null) filters.before = before;
      if (cursor) filters.after = cursor;
      const page = await request(room, filters);
      if (cursor && (ticket !== poll || document.hidden || !panel.open || replyTo || pending || input.value || extra.dirty || root.activeElement || list.scrollTop !== 0)) return;
      // A different tab can change the account between two room reads.
      // Drop both the active composer and drafts parked under other replies
      // before making the refreshed room interactive again.
      const changed = viewer !== undefined && viewer !== page.viewer;
      const discarded = changed && (input.value || title.value || pending || drafts.size || extra.dirty);
      if (changed) {
        drafts.clear();
        extra.restore();
        pending = undefined;
        input.value = title.value = "";
        setReply(null,false);
      }
      viewer = page.viewer;
      if (changed) for (const row of list.children) syncViewer.get(row)();
      const notice = discarded ? "Account changed. Unsent drafts were cleared." : "";
      login.hidden = !!viewer;
      composer.hidden = !viewer || room === "connections";
      const rows = page.items.map(card);
      if (cursor) {
        if (!rows.length && !changed) return;
        // Include no gaps if more than a page arrived while away. The
        // existing timeline is still intact until the reader refreshes.
        if (page.next != null) {
          status.textContent = [notice, "New messages available. Refresh to see the latest."].filter(Boolean).join(" ");
          return;
        }
        list.prepend(...rows.reverse());
        while (list.childElementCount > 25) {
          list.lastElementChild.remove();
          next = Number(list.lastElementChild.dataset.seq);
        }
        older.hidden = next == null;
        list.scrollTop = 0;
        status.textContent = notice;
        return;
      }
      if (before == null) {
        if (page.parent) {
          rows.unshift(card(page.parent));
          if (!replyTo) setReply(page.parent,false);
        }
        list.replaceChildren(...rows);
        list.scrollTop = 0;
      } else list.append(...rows);
      browsingHistory = before != null;
      next = page.next;
      older.hidden = next == null;
      status.textContent = notice || (posted ? "Posted publicly." : list.children.length ? "" : "No posts yet.");
    } catch (error) {
      if (cursor && ticket !== poll) return;
      status.textContent = (posted ? "Posted publicly. Refresh to see your post. " : "") + error.message;
    } finally {
      if (!cursor) lock(false);
      else if (ticket === poll) poll = null;
    }
  }
  composer.onsubmit = event => {
    event.preventDefault();
    load(undefined, true);
  };
  panel.ontoggle = () => { if (panel.open) load(); };
  panel.open = !!embed || primary || room === "chat" || room === "forum";
  // Refresh the session on return from Launchpad sign-in in another tab.
  let signingIn = false;
  login.onclick = () => { signingIn = true; };
  function resume() {
    if (signingIn && !document.hidden && panel.open && !busy) {
      signingIn = false;
      load();
    }
  }
  window.addEventListener("focus",resume,{signal});
  document.addEventListener("visibilitychange",resume,{signal});
  // Only follow an active chat at the latest page. Never interrupt composition,
  // a selected reply, retries or someone reading the history.
  if (!forum && (room === "chat" || primary || embed)) {
    const timer = setInterval(() => {
      if (thread === null && panel.open && !document.hidden && guard() && !root.activeElement &&
          !browsingHistory && !replyTo && !pending && !input.value && !extra.dirty && list.scrollTop === 0) load(null,false,true);
    }, 30000);
    signal.addEventListener("abort",()=>clearInterval(timer),{once:true});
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
    startFollowing({guard:pageConnected});
    mount(room);
  }
}
