import { personBadge } from "../community/people.mjs";
import { createAtlasEmbedCard, mountEditor, parseAtlasEmbed, renderAtlasEmbedHTML } from "./editor.mjs";

export { createAtlasEmbedCard, parseAtlasEmbed, renderAtlasEmbedHTML };

const $ = (id) => document.getElementById(id);
const pageURL = (id) => "/try/pages/?id=" + encodeURIComponent(id);
const pageId = new URL(location.href).searchParams.get("id");
const dateFormat = new Intl.DateTimeFormat(undefined, {
  year: "numeric", month: "short", day: "numeric", hour: "numeric", minute: "2-digit",
});
const labels = { personal: "Personal", group: "Group", public: "Public" };
const writers = { owner: "Owner and named writers", group: "Group members", public: "Anyone signed in" };
const options = $("page-options");
const form = $("page-form");
const scopeInput = $("page-scope");
const writeInput = $("page-write");
const groupInput = $("page-group");
let viewer, page, editor, groups, editing, busy = false;
let knownPages = [];
let filter = "", next = null, searchTimer, request = 0;

async function api(body) {
  let response;
  try {
    response = await fetch("/try/pages/api", {
      method: "POST", cache: "no-store", credentials: "same-origin", referrerPolicy: "no-referrer",
      headers: { "content-type": "application/json" }, signal: AbortSignal.timeout(20000),
      body: JSON.stringify(body),
    });
  } catch {
    throw Error("Can’t reach Pages. Check your connection and try again.");
  }
  const data = await response.json().catch(() => null);
  if (!response.ok || !data) {
    const error = Error(data?.error || "Pages didn’t respond. Please try again.");
    error.status = response.status;
    error.reset = data?.reset;
    error.viewer = data?.viewer;
    throw error;
  }
  return data;
}

function el(tag, text, className) {
  const node = document.createElement(tag);
  if (text) node.textContent = text;
  if (className) node.className = className;
  return node;
}

function message(id, text = "", level = "info") {
  const target = $(id);
  if (target.textContent !== text) target.textContent = text;
  if (target.dataset.level !== level) target.dataset.level = level;
}

function setViewer(id) {
  if (viewer === id) return;
  resetOptions();
  viewer = id;
  $("new-page").disabled = false;
  if (id) {
    $("viewer").replaceChildren(personBadge(id, viewer, "pages"));
  } else {
    const signIn = el("a", "Sign in", "pg-btn button");
    signIn.href = "/try/store/?account=1";
    signIn.target = "_blank";
    signIn.rel = "noopener noreferrer";
    $("viewer").replaceChildren(signIn);
  }
}

function scopeTag(scope) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  const use = document.createElementNS(svg.namespaceURI, "use");
  use.setAttribute("href", "#icon-" + scope);
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.append(use);
  const tag = el("span", null, "pg-tag pg-" + scope);
  tag.append(svg, labels[scope]);
  return tag;
}

function pageRow(item) {
  const row = el("li");
  const link = el("a", null, "pg-page-link");
  const title = el("bdi", item.title);
  const time = el("time", dateFormat.format(item.updated));
  time.dateTime = new Date(item.updated).toISOString();
  link.href = pageURL(item.id);
  link.dataset.pageId = item.id;
  link.append(scopeTag(item.scope), title);
  row.append(link, personBadge(item.owner, viewer, "pages"), time);
  return row;
}

function search(delay = 0) {
  clearTimeout(searchTimer);
  request++;
  next = null;
  $("more-pages").hidden = true;
  searchTimer = setTimeout(() => listPages(), delay);
}

async function listPages(before = null) {
  const serial = ++request;
  const q = $("search-pages").value.trim();
  const params = { op: "list" };
  if (before) params.before = before;
  if (q) params.q = q;
  if (filter) params.scope = filter;
  const list = $("page-list");
  message("notice");
  $("retry").hidden = true;
  $("more-pages").hidden = true;
  $("empty").hidden = true;
  if (!before) list.replaceChildren();
  list.setAttribute("aria-busy", "true");
  message("list-status", "Loading pages…");
  try {
    const result = await api(params);
    if (serial !== request) return;
    if (before && result.viewer !== viewer) return listPages();
    setViewer(result.viewer);
    groups = result.groups;
    if (!before) knownPages = result.pages.map((p) => ({ id: p.id, title: p.title }));
    else for (const p of result.pages) if (!knownPages.some((k) => k.id === p.id)) knownPages.push({ id: p.id, title: p.title });
    list.append(...result.pages.map(pageRow));
    next = result.next;
    $("more-pages").hidden = !next;
    if (!list.children.length) {
      $("empty").textContent = q ? "No matching pages. Try another title."
        : filter === "public" ? "No public pages yet."
        : viewer ? "No pages here yet. Choose New page to start writing."
        : "Sign in to create a page or open pages shared with you.";
      $("empty").hidden = false;
    }
    const count = list.children.length;
    message("list-status", count ? "Recently edited · " + count + (next ? "+" : "") : "");
  } catch (error) {
    if (serial !== request) return;
    message("list-status");
    message("notice", error.message, "error");
    $("retry").hidden = false;
  } finally {
    if (serial === request) list.removeAttribute("aria-busy");
  }
}

function showAccess(updated) {
  if (!updated) return;
  const previous = page;
  page = updated;
  if (previous?.title !== page.title) {
    $("doc-title").textContent = page.title;
    document.title = page.title + " · Pages";
  }
  if (previous?.owner !== page.owner) $("owner").replaceChildren(personBadge(page.owner, viewer, "pages"));
  if (previous?.scope !== page.scope) $("scope-tag").replaceChildren(scopeTag(page.scope));
  $("edit-access").hidden = !page.canManage;
  $("mode").textContent = page.canEdit ? "Editing" : "Read only";
  $("writers").textContent = page.write === "owner" && page.writers?.length === 0
    ? "Owner only" : writers[page.write];
  $("last-edit").textContent = dateFormat.format(page.updated);
  $("source-page").hidden = !page.source;
  if (page.source) $("source-page").href = pageURL(page.source);
}

function resetOptions() {
  options.close();
  $("deletion").close();
  $("login").close();
  form.reset();
  groupInput.replaceChildren();
  groups = editing = null;
  individualAccess();
  $("delete-title").textContent = "";
}

function lostAccess(dirty) {
  page = null;
  resetOptions();
  viewer = undefined;
  $("viewer").replaceChildren();
  $("neighbors").replaceChildren();
  $("page-aside").hidden = true;
  $("doc-info").hidden = true;
  $("doc-head").hidden = true;
  $("share-url").hidden = true;
  $("share-url").value = "";
  $("source-page").removeAttribute("href");
  for (const id of ["owner", "doc-title", "writers", "last-edit", "scope-tag", "action-status"]) $(id).replaceChildren();
  document.title = "Pages · ID";
  if (!dirty) {
    editor?.destroy();
    editor = null;
    $("workspace").hidden = true;
    $("editor").replaceChildren();
    $("retry").hidden = false;
    $("retry").onclick = () => location.reload();
  }
  message("notice", "Your ID or page access changed. Return to Pages to check what’s available.", "error");
}

let peerKey;
function showPeers(peers) {
  if (!page) return;
  const ids = [...new Set(peers.map((peer) => peer.id).filter(Boolean))].sort();
  const key = ids.join();
  if (peerKey === key) return;
  peerKey = key;
  $("peer-count").textContent = String(ids.length);
  $("neighbors").replaceChildren(...ids.map((id) => {
    const row = el("div");
    row.append(personBadge(id, viewer, "pages"));
    if (id === viewer) row.append(el("small", "You"));
    return row;
  }));
  if (!ids.length) $("neighbors").append(el("p", "No active IDs", "pg-caption"));
}

async function openPage() {
  $("retry").hidden = true;
  message("notice", "Opening page…");
  try {
    if (!/^[a-f0-9]{32}$/.test(pageId)) throw Error("Invalid page link. Open Pages to find a page.");
    const result = await api({ op: "open", id: pageId });
    setViewer(result.viewer);
    showAccess(result.page);
    showPeers(result.peers || []);
    $("workspace").hidden = false;
    $("presence").open = $("about-page").open = matchMedia("(min-width: 62rem)").matches;
    knownPages = [{ id: result.page.id, title: result.page.title }];
    api({ op: "list" }).then((listData) => {
      if (listData?.pages?.length && page?.id === result.page.id) {
        knownPages = listData.pages.map((p) => ({ id: p.id, title: p.title }));
      }
    }).catch(() => { /* Offline fallback keeps current page title. */ });
    editor = mountEditor({
      mount: $("editor"), page, doc: result.doc, viewer, api,
      localPages: () => knownPages,
      onStatus: (text, level) => message("save-status", text, level),
      onPeers: showPeers,
      onAccess: (updated, state) => updated ? showAccess(updated) : lostAccess(state?.dirty),
    });
    message("notice");
  } catch (error) {
    if (!viewer) setViewer(error.viewer || null);
    $("workspace").hidden = true;
    message("notice", error.message, "error");
    $("retry").hidden = false;
  }
}

// The form holds the policy revision the owner actually saw. A live update
// must never silently advance it while access controls are being changed.
function updateControls() {
  const scope = scopeInput.value;
  const group = scope === "group";
  $("group-fields").hidden = !group;
  groupInput.required = group;
  groupInput.disabled = !group || !groups?.length;
  $("save-page").disabled = busy || (group && !groupInput.value);
  for (const option of writeInput.options) {
    option.hidden = option.disabled = option.value !== "owner" && option.value !== scope;
  }
  if (writeInput.selectedOptions[0]?.disabled) writeInput.value = "owner";
  const warning = {
    personal: "Readers and writers you add can open this page.",
    group: "Named writers and readers must also belong to this group.",
    public: "Anyone can read this page and see its images.",
  };
  $("access-hint").textContent = warning[scope];
}

function fillGroups(selected) {
  const values = groups || [];
  const placeholder = values.length ? "Choose a group" : "No groups";
  groupInput.replaceChildren(new Option(placeholder, ""), ...values.map((g) => new Option(g.name, g.id)));
  if (selected) groupInput.value = selected;
  message("groups-hint", values.length ? "" : "Create or join a group in Chat first.");
  updateControls();
}

function splitIDs(value) {
  return [...new Set(value.trim().split(/[\s,]+/).filter(Boolean))];
}
const validID = (id) => /^u-[0-9a-f]{64}$/.test(id) && id !== "u-" + "0".repeat(64);

function individualAccess() {
  let count = 0;
  for (const role of ["writer", "reader"]) {
    const input = $("page-" + role + "s");
    const ids = splitIDs(input.value);
    count += ids.length;
    const previews = $(role + "-previews");
    const valid = ids.filter(validID).slice(0, 32);
    if (previews.dataset.ids === valid.join()) continue;
    previews.dataset.ids = valid.join();
    previews.replaceChildren(...valid.map((id) => {
      const row = el("div");
      const remove = el("button", "×", "pg-icon");
      remove.type = "button";
      remove.setAttribute("aria-label", "Remove " + role + " " + id);
      remove.onclick = () => {
        input.value = splitIDs(input.value).filter((value) => value !== id).join("\n");
        individualAccess();
        input.focus();
      };
      row.append(personBadge(id, viewer, "pages"), remove);
      return row;
    }));
  }
  $("access-count").textContent = count ? "(" + count + ")" : "";
}

async function openOptions(source = null) {
  if (!viewer) return $("login").showModal();
  editing = source;
  form.reset();
  message("form-error");
  $("options-title").textContent = source ? "Page settings" : "New page";
  $("page-title").value = source?.title || "";
  scopeInput.value = source?.scope || "personal";
  writeInput.value = source?.write || "owner";
  $("page-writers").value = (source?.writers || []).join("\n");
  $("page-readers").value = (source?.readers || []).join("\n");
  $("individual-access").open = false;
  $("delete-page").hidden = !source;
  $("save-page").textContent = source ? "Save changes" : "Create page";
  individualAccess();
  fillGroups(source?.group);
  options.showModal();
  if (source) $("page-title").select();
  if (groups) return;
  message("groups-hint", "Loading groups…");
  try {
    const data = await api({ op: "list" });
    if (!options.open || editing !== source) return;
    if (data.viewer !== viewer) {
      if (page) editor.loseAccess(data.viewer);
      else search();
      return;
    }
    groups = data.groups;
    fillGroups(source?.group);
  } catch (error) {
    message("groups-hint", error.message, "error");
  }
}

function accessValues() {
  const title = $("page-title").value.trim();
  if (!title) {
    $("page-title").focus();
    throw Error("Enter a page title.");
  }
  const scope = scopeInput.value;
  const group = scope === "group" ? groupInput.value : null;
  if (scope === "group" && !group) throw Error("Choose a group.");
  const readers = splitIDs($("page-readers").value);
  const namedWriters = splitIDs($("page-writers").value);
  if (readers.length > 32 || namedWriters.length > 32) {
    $("individual-access").open = true;
    throw Error("Use up to 32 writers and 32 readers.");
  }
  for (const [ids, input] of [[namedWriters, "page-writers"], [readers, "page-readers"]]) {
    if (ids.some((id) => !validID(id))) {
      $("individual-access").open = true;
      $(input).focus();
      throw Error("Each full ID starts with u- followed by 64 lowercase hexadecimal characters.");
    }
  }
  if (readers.some((id) => namedWriters.includes(id))) {
    $("individual-access").open = true;
    throw Error("A writer already has read access. List each ID once.");
  }
  return { title, scope, group, write: writeInput.value, readers, writers: namedWriters };
}

async function mutate(body, errorID) {
  if (busy) return;
  busy = true;
  message(errorID);
  for (const id of ["save-page", "confirm-delete", "fork-page", "edit-access", "delete-page"]) $(id).disabled = true;
  const active = editor;
  const actor = viewer;
  try {
    if (active && (!(await active.flush()) || !page || active !== editor)) {
      throw Error("Wait for your edits to save before continuing.");
    }
    const result = await api({ ...body, actor });
    if (body.op === "delete") {
      location.replace("/try/pages/");
      return;
    }
    if (actor !== viewer || active !== editor || (active && !page)) return;
    if (body.op === "access") {
      showAccess(result.page);
      active.setAccess(result.page);
      options.close();
      message("action-status", "Page settings saved.", "success");
    } else if (active?.dirty()) {
      // A local edit arrived during the request. Do not unload it.
      const link = el("a", "Open your copy");
      link.href = pageURL(result.page.id);
      $("action-status").replaceChildren(link);
    } else {
      location.assign(pageURL(result.page.id));
    }
  } catch (error) {
    message(errorID, error.message, "error");
  } finally {
    busy = false;
    for (const id of ["confirm-delete", "fork-page", "edit-access", "delete-page"]) $(id).disabled = false;
    updateControls();
  }
}

$("share-page").onclick = async () => {
  const link = new URL(pageURL(page.id), location.origin).href;
  try {
    await navigator.clipboard.writeText(link);
    $("share-url").hidden = true;
    message("action-status", "Link copied. Page permissions stay the same.", "success");
  } catch {
    if (!page) return;
    const input = $("share-url");
    input.value = link;
    input.hidden = false;
    input.select();
    message("action-status", "Copy the selected link. Page permissions stay the same.");
  }
};
$("fork-page").onclick = () => {
  if (!viewer) return $("login").showModal();
  const title = Array.from(page.title).slice(0, 92).join("") + " (fork)";
  mutate({ op: "fork", id: page.id, title }, "action-status");
};
$("new-page").onclick = () => openOptions();
$("edit-access").onclick = () => openOptions(page);
$("delete-page").onclick = () => {
  message("delete-error");
  $("delete-title").textContent = editing.title;
  $("deletion").showModal();
};
$("confirm-delete").onclick = () => {
  mutate({ op: "delete", id: editing.id, policy: editing.policy }, "delete-error");
};
form.onsubmit = (event) => {
  event.preventDefault();
  try {
    const command = editing ? { op: "access", id: editing.id, policy: editing.policy } : { op: "create" };
    mutate({ ...command, ...accessValues() }, "form-error");
  } catch (error) {
    message("form-error", error.message, "error");
  }
};
scopeInput.onchange = () => {
  writeInput.value = "owner";
  updateControls();
};
groupInput.onchange = updateControls;
$("page-readers").oninput = $("page-writers").oninput = individualAccess;
for (const button of document.querySelectorAll("[data-close]")) {
  button.onclick = () => { if (!busy) button.closest("dialog").close(); };
}
for (const dialog of document.querySelectorAll(".pg-dialog")) {
  dialog.oncancel = (event) => { if (busy) event.preventDefault(); };
}

$("retry").onclick = () => pageId === null ? search() : openPage();
$("search-pages").oninput = () => search(210);
$("refresh").onclick = () => search();
$("more-pages").onclick = () => { if (next) listPages(next); };
const tabs = document.querySelectorAll(".pg-tabs button");
for (const tab of tabs) tab.onclick = () => {
  filter = tab.dataset.scope;
  for (const t of tabs) t.setAttribute("aria-pressed", String(t === tab));
  search();
};

function hasUnsavedWork() {
  return editor?.dirty() || !!$("editor").querySelector(".page-recovery");
}
// Only return save state to the Android WebView. Never expose document text.
window.launchpadHasPendingEdits = () => busy || hasUnsavedWork();
window.launchpadFlushEdits = async () => {
  const active = editor;
  if (busy || (active?.dirty() && !await active.flush())) return false;
  return editor === active && !window.launchpadHasPendingEdits();
};
// Android WebViews can navigate without a beforeunload confirmation.
// Drain pending edits before following the in-app navigation links.
for (const link of document.querySelectorAll(".pg-bar a, #source-page")) {
  link.addEventListener("click", async (event) => {
    if (event.defaultPrevented || event.button || event.ctrlKey || event.metaKey ||
        event.shiftKey || event.altKey || link.target === "_blank" || !hasUnsavedWork()) return;
    event.preventDefault();
    if (await window.launchpadFlushEdits()) location.assign(link.href);
    else if (page) message("action-status", "Some changes haven’t saved yet. Check the save status before leaving.", "error");
  });
}
window.addEventListener("beforeunload", (event) => {
  if (!hasUnsavedWork()) return;
  event.preventDefault();
  event.returnValue = true;
});
window.addEventListener("pageshow", (event) => {
  if (event.persisted && !hasUnsavedWork()) location.reload();
});
document.addEventListener("visibilitychange", () => {
  if (!document.hidden && !busy && pageId === null) search();
});

if (pageId === null) {
  $("library").hidden = false;
  listPages();
} else openPage();
