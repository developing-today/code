// The host pages keep their own application state. Opening Activity is the
// only trigger for a feed request. Never include app parameters in that URL.
import { conversationURL, graphId, normalizeTarget } from "./discussion.mjs";
import { renderRecents } from "./recents.mjs";
import { hasOverride } from "./target.mjs";

const publicOrigin = "https://id-launchpad.developing-today.workers.dev";
const roomName = /^[a-z0-9][a-z0-9_-]{0,47}$/;
const pageSize = 10;
const dates = new Intl.DateTimeFormat(undefined, {dateStyle:"medium", timeStyle:"short"});

function enabled() {
  return ["https:", "http:"].includes(location.protocol) && !hasOverride(new URLSearchParams(location.search));
}

function el(tag, text, attrs = {}) {
  const node = document.createElement(tag);
  if (text != null) node.textContent = text;
  for (const [name, value] of Object.entries(attrs)) node.setAttribute(name, value);
  return node;
}

function link(href, text) {
  let external = false;
  try {
    const parsed = new URL(href, location.origin);
    external = parsed.origin !== location.origin || !parsed.pathname.startsWith("/try/");
  } catch {
    external = !String(href || "").startsWith("/try/");
  }
  return el("a", text, external ? {href, target:"_blank", rel:"noopener noreferrer"} : {href});
}

function row(item, origin, showRoom, showSubject, profiles) {
  const {room, id, actor, target} = item;
  if (typeof room !== "string" || !roomName.test(room) || !graphId.test(id) || typeof actor !== "string" ||
      !Number.isSafeInteger(item.created)) throw new Error("Invalid feed entry");
  const pack = room === "connections";
  const path = pack ? "/try/graph/?pack=" + encodeURIComponent(id) :
    conversationURL(room, id, room === "forum", target);
  const entry = el("li");
  const meta = el("div", null, {class:"activity-meta"});
  const filter = el("button", "#" + room, {type:"button", "aria-label":"Show activity in " + room});
  filter.onclick = () => showRoom(room);
  const date = new Date(item.created);
  const by = actor.length > 22 ? actor.slice(0, 7) + "…" + actor.slice(-9) : actor;
  // A bridged Explorer feed has no Launchpad viewer. Do not turn a
  // public feed into a lookup against a different account or host.
  const person = profiles && /^u-[0-9a-f]{64}$/.test(actor)
    ? profiles.personBadge(actor, undefined) : el("bdi", /^u-[0-9a-f]{64}$/.test(actor)?"Member":by);
  meta.append(filter, person, el("time", dates.format(date), {datetime:date.toISOString()}));
  const tags = [item.category, item.replyTo && "Reply", item.image && "Image", item.quote && "Quote"].filter(Boolean);
  if (tags.length) meta.append(el("span", tags.join(" · ")));
  const open = link(origin + path);
  let {text, title} = item;
  if (pack) title = "Collection · " + (item.label || id.slice(-12));
  if (room === "forum" && !title && !item.replyTo) {
    const heading = /^([^\n]{1,120})\n\n/.exec(text);
    if (heading) {
      title = heading[1];
      text = text.slice(heading[0].length);
    }
  }
  if (title) open.append(el("strong", title, {dir:"auto"}));
  if (!pack && text) open.append(el("span", text, {dir:"auto"}));
  if (!open.textContent) open.textContent = "View post";
  entry.append(meta, open);
  // A public subject can filter the graph. Never navigate to a supplied URL.
  if (target) {
    const subject = el(showSubject ? "button" : "small", target, {dir:"auto", title:target, class:"activity-subject"});
    if (showSubject) {
      const normalized = normalizeTarget(target);
      subject.setAttribute("aria-label", "Show activity for " + normalized);
      subject.onclick = () => showSubject(normalized);
    }
    entry.append(subject);
  }
  return entry;
}

function mount(button) {
  const launchpad = document.body.hasAttribute("data-public-activity");
  const css = el("link", null, {rel:"stylesheet", href:"/try/community/activity.css"});
  document.head.append(css);
  const dialog = el("dialog", null, {id:"activity", "aria-labelledby":"activity-title"});
  const top = el("div", null, {class:"activity-bar"});
  const close = el("button", "Close", {type:"button", id:"activity-close", autofocus:""});
  top.append(el("h2", "Activity", {id:"activity-title"}), close);
  const recents = el("div", null, {id:"activity-recents"});
  const form = el("form", null, {class:"activity-bar"});
  const feed = el("select", null, {id:"activity-feed", "aria-label":"Public feed"});
  const options = [
    ["recent","Latest activity"], ["forum","Forum"], ["chat","Chat"],
    ["links","Link discussions"], ["connections","Collections"], ["room","By room"],
  ];
  if (launchpad) options.push(["mine","My public activity"]);
  for (const [value, label] of options) feed.append(el("option", label, {value}));
  const subjectOption = el("option", "By subject", {value:"target"});
  const subject = el("small", null, {id:"activity-target", dir:"auto"});
  const room = el("input", null, {
    id:"activity-room", placeholder:"Room name", "aria-label":"Room name", maxlength:48,
    autocomplete:"off", autocapitalize:"none", spellcheck:"false",
  });
  const refresh = el("button", "Refresh", {id:"activity-refresh"});
  form.append(feed, room, refresh);
  const status = el("p", null, {id:"activity-status", role:"status"});
  const list = el("ol", null, {id:"activity-list", "aria-label":"Public activity", tabindex:"0"});
  const pager = el("div", null, {class:"activity-bar"});
  const newer = el("button", "← Newer", {id:"activity-newer"});
  const older = el("button", "Older →", {id:"activity-older"});
  pager.append(newer, older);
  dialog.append(top, recents, el("h3", "Public activity"), form, subject, status, list, pager);
  document.body.append(dialog);

  let pending, people;
  // Retain only numeric cursors while paging. Back and Refresh read fresh data.
  let cursors, next;
  function clear() {
    pending?.abort();
    pending = null;
    list.replaceChildren();
    list.setAttribute("aria-busy", "false");
    pager.hidden = true;
    refresh.disabled = false;
    cursors = [];
    next = null;
    status.textContent = "";
  }

  async function load(pages = []) {
    const paging = pager.contains(document.activeElement);
    clear();
    const mine = feed.value === "mine";
    if (!dialog.open || !enabled() || (mine && !launchpad)) return;
    const params = new URLSearchParams({feed:feed.value, limit:pageSize});
    if (feed.value === "target") {
      if (!launchpad || !subject.textContent) return;
      params.set("target", subject.textContent);
    } else {
      subject.textContent = "";
      subjectOption.remove();
    }
    if (feed.value === "room") {
      if (!roomName.test(room.value)) {
        status.textContent = "Enter a room like chat. Start with a lowercase letter or number. Dashes and underscores are allowed.";
        room.focus();
        return;
      }
      params.set("room", room.value);
    }
    if (!navigator.onLine) {
      status.textContent = "You’re offline. Reconnect and refresh to see public activity.";
      return;
    }
    if (pages.length) params.set("before", pages.at(-1));
    const request = new AbortController();
    pending = request;
    refresh.disabled = true;
    list.setAttribute("aria-busy", "true");
    status.textContent = "Loading public activity…";
    try {
      const response = await fetch("/try/graph/api?" + params, {
        signal:request.signal, cache:"no-store", redirect:"error", referrerPolicy:"no-referrer",
        credentials:launchpad && !mine ? "omit" : "same-origin",
      });
      if (pending !== request || !dialog.open || !enabled()) return;
      if (mine && (response.status === 401 || response.status === 403)) {
        status.replaceChildren(link("/try/store/?signin=1", "Sign in on Launchpad"), " then refresh to see your public activity.");
        return;
      }
      if (!response.ok) throw new Error("Unavailable feed");
      const page = await response.json();
      if (pending !== request || !dialog.open || !enabled()) return;
      if (!Array.isArray(page.items) || page.items.length > pageSize) throw new Error("Invalid feed");
      const origin = response.headers.get("X-ID-Public-Origin") === publicOrigin ? publicOrigin : "";
      const profiles = launchpad && !origin && document.body.hasAttribute("data-people")
        ? (people ??= await import("./people.mjs").catch(()=>null)) : null;
      if (pending !== request || !dialog.open || !enabled()) return;
      const rows = page.items.map(item => row(item, origin, showRoom, launchpad && showSubject, profiles));
      list.replaceChildren(...rows);
      list.scrollTop = 0;
      cursors = pages;
      next = page.next;
      newer.disabled = !pages.length;
      older.disabled = !Number.isSafeInteger(next) || next <= 0 ||
        (pages.length > 0 && next >= pages.at(-1));
      pager.hidden = newer.disabled && older.disabled;
      status.textContent = rows.length ? "Page " + (pages.length + 1) + " · Newest first · Opens in a new tab" :
        !older.disabled ? "No matches in this range. Choose Older to keep looking." :
        pages.length ? "No older activity." : "No public activity here yet.";
      if (paging && rows.length) list.focus();
    } catch {
      if (pending === request) status.textContent = "Couldn’t load public activity. Refresh to try again.";
    } finally {
      if (pending === request) {
        pending = null;
        refresh.disabled = false;
        list.setAttribute("aria-busy", "false");
      }
    }
  }

  function showRoom(name) {
    feed.value = "room";
    room.value = name;
    room.hidden = false;
    room.focus();
    load();
  }
  function showSubject(target) {
    subject.textContent = target;
    feed.append(subjectOption);
    feed.value = "target";
    room.hidden = true;
    feed.focus();
    load();
  }
  feed.onchange = () => {
    room.hidden = feed.value !== "room";
    load();
  };
  room.oninput = () => {
    clear();
    status.textContent = "Press Enter or Refresh to see this room.";
  };
  form.onsubmit = event => {
    event.preventDefault();
    load();
  };
  newer.onclick = () => load(cursors.slice(0, -1));
  older.onclick = () => load([...cursors, next]);
  close.onclick = () => dialog.close();
  dialog.onclose = () => {
    if (dialog.open) return;
    clear();
    recents.replaceChildren();
    subject.textContent = "";
    if (activityHash()) history.replaceState(history.state, "", location.pathname + location.search);
  };
  function open(name = "") {
    if (!enabled()) return;
    feed.value = name ? "room" : "recent";
    room.value = name;
    room.hidden = !name;
    if (!dialog.open) {
      renderRecents(recents);
      dialog.showModal();
    }
    load();
  }
  button.onclick = () => open();
  button.hidden = false;
  button.setAttribute("aria-controls", dialog.id);
  window.addEventListener("pagehide", () => {
    clear();
    dialog.close();
  });
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden && dialog.open && launchpad && enabled() && list.querySelector(".id-person")) people?.refreshPeople();
    if (document.hidden && dialog.open && feed.value === "mine") {
      clear();
      status.textContent = "Refresh to see the current account’s public activity.";
    }
  });
  function activityHash() {
    return /^#activity(?:\/room\/([a-z0-9][a-z0-9_-]{0,47}))?$/.exec(location.hash);
  }
  const followHash = () => {
    const match = activityHash();
    if (match) open(match[1]);
  };
  window.addEventListener("hashchange", followHash);
  followHash();
}

if (typeof document !== "undefined" && enabled()) {
  const button = document.querySelector("[data-activity-open]");
  if (button) mount(button);
}
