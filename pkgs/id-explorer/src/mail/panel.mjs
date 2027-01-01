// One script for both top-level applications. It contains no credentials,
// principal, mail metadata or configurable URLs. Keep the browser source
// literal so neither Worker bundler can introduce references to its helpers.
const script = String.raw`
(() => {
  if (window !== window.top || location.protocol !== "https:") return;
  const nav = document.querySelector("body > header > .bar, body > header.top");
  if (!nav || nav.querySelector("[data-mail-panel]")) return;

  const token = value => typeof value === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(value);
  const fields = (value, keys) => value && typeof value === "object" && !Array.isArray(value) &&
    Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
  function check(ok) {
    if (!ok) throw Error("Mail notifications unavailable");
  }
  function el(tag, text) {
    const node = document.createElement(tag);
    if (text !== undefined) node.textContent = text;
    return node;
  }
  function button(label, click) {
    const node = el("button", label);
    node.type = "button";
    node.addEventListener("click", click);
    return node;
  }

  const accountTools = document.querySelector("dialog#modal");
  let viewer, pending, dialog, list, refreshTimer;
  let managingIDs = false, leaving = false, sessionRequests = 0;
  const entry = button("Mail notifications", open);
  entry.dataset.mailPanel = "";
  entry.setAttribute("aria-haspopup", "dialog");
  entry.setAttribute("aria-label", "Mail notifications");
  entry.title = "Mail notifications";
  const narrow = matchMedia("(max-width: 640px)");
  function fit() { entry.textContent = narrow.matches ? "Mail" : "Mail notifications"; }
  fit();
  narrow.addEventListener("change", fit);

  function dismiss() {
    clearTimeout(refreshTimer);
    pending?.abort();
    pending = null;
    dialog?.replaceChildren();
    dialog?.close();
    dialog?.remove();
    dialog = list = null;
  }
  function forget() {
    managingIDs = false;
    dismiss();
    entry.remove();
    viewer = null;
  }
  async function request(body, task) {
    const reply = await fetch("/private/mail-notifications", {
      method: "POST", mode: "same-origin", credentials: "same-origin", redirect: "error",
      cache: "no-store", referrerPolicy: "same-origin", signal: task.signal,
      headers: { "content-type": "application/json" }, body: JSON.stringify(body),
    });
    check(reply.status === 200 && !reply.redirected &&
      reply.headers.get("content-type")?.split(";")[0] === "application/json");
    const result = await reply.json();
    check(pending === task && !task.signal.aborted && !document.hidden && nav.isConnected);
    return result;
  }

  async function refresh(before = null, mark = null) {
    if (leaving || sessionRequests) return;
    clearTimeout(refreshTimer);
    pending?.abort();
    const task = pending = new AbortController();
    const timeout = setTimeout(() => task.abort(), 15000);
    list?.replaceChildren(el("p", "Checking notifications…"));
    try {
      if (mark) {
        const ack = await request({ op: "mark", viewer, ...mark }, task);
        check(fields(ack, ["id", "read"]) && ack.id === mark.id && ack.read === mark.read);
      }
      const query = { op: "list" };
      if (viewer) query.viewer = viewer;
      if (before) query.before = before;
      const page = await request(query, task);
      check(fields(page, ["viewer", "items", "next"]) && token(page.viewer) &&
        (!viewer || viewer === page.viewer) && Array.isArray(page.items) && page.items.length <= 20 &&
        (page.next === null || (token(page.next) && page.next !== before)) &&
        page.items.every(row => fields(row, ["id", "ref", "at", "read"]) &&
          token(row.id) && token(row.ref) && Number.isSafeInteger(row.at) &&
          row.at >= 0 && row.at <= 8640000000000000 && typeof row.read === "boolean"));
      viewer = page.viewer;
      if (!entry.isConnected) nav.append(entry);
      if (dialog?.open) {
        render(page, before);
        refreshTimer = setTimeout(() => refresh(before), 60000);
      }
    } catch {
      if (pending === task) forget();
    } finally {
      clearTimeout(timeout);
      if (pending === task) pending = null;
    }
  }

  function render({ items, next }, before) {
    list.replaceChildren();
    if (!items.length) list.append(el("p", "No priority email notifications."));
    for (const item of items) {
      const row = el("article");
      row.style.paddingBlock = "1rem";
      row.style.borderBlockStart = "1px solid currentColor";
      const date = new Date(item.at);
      const time = el("time", date.toLocaleString());
      time.dateTime = date.toISOString();
      const id = el("code", item.id);
      id.style.display = "block";
      id.style.overflowWrap = "anywhere";
      id.style.userSelect = "all";
      id.style.marginBlock = "0.6rem";
      id.setAttribute("aria-label", "Notification ID");
      row.append(el("strong", item.read ? "Read" : "Unread"), el("span", " · "), time, id,
        button(item.read ? "Mark unread" : "Mark read",
          () => refresh(before, { id: item.id, read: !item.read })));
      list.append(row);
    }
    if (before) list.append(button("Newest mail", () => refresh()));
    if (next) list.append(button("Older mail", () => refresh(next)));
  }

  function open() {
    if (!viewer || dialog) return;
    const view = dialog = el("dialog");
    view.setAttribute("aria-label", "Mail notifications");
    Object.assign(view.style, { width: "min(92vw, 34rem)", maxHeight: "84dvh",
      boxSizing: "border-box", overflow: "auto", overscrollBehavior: "contain" });
    const controls = el("div");
    Object.assign(controls.style, { display: "flex", gap: "0.5rem", flexWrap: "wrap" });
    controls.append(button("Refresh", () => refresh()), button("Close", dismiss));
    list = el("div");
    list.setAttribute("aria-live", "polite");
    view.append(controls, el("h2", "Priority DMCA email"),
      el("p", "Read status is shared across PM and ID. Marking a message read does not resolve a claim."), list);
    view.addEventListener("close", () => { if (dialog === view) dismiss(); });
    document.body.append(view);
    view.showModal();
    refresh();
  }

  // Never leave private data on a hidden page, in a restored history entry
  // or on screen after the host changes accounts.
  window.addEventListener("pagehide", forget);
  window.addEventListener("storage", event => {
    if (event.key === "id.launchpad.auth-changed" || event.key === null) forget();
  });
  window.addEventListener("pageshow", event => { if (event.persisted && !document.hidden) refresh(); });
  document.addEventListener("visibilitychange", () => {
    if (managingIDs && accountTools?.open) return;
    if (document.hidden) forget(); else refresh();
  });
  function leave() {
    leaving = true;
    forget();
  }
  for (const name of ["id-account-changed", "signout", "logout"]) window.addEventListener(name, leave);
  // Linked-ID switches, logout, passkey completion and Android sign-in
  // all use the host's session boundary. Several requests may overlap.
  window.addEventListener("id-session-pending", () => {
    sessionRequests++;
    forget();
  });
  window.addEventListener("id-session-recheck", () => {
    if (!sessionRequests) return;
    sessionRequests--;
    if (sessionRequests || leaving) return;
    if (accountTools?.open) managingIDs = true;
    else if (!document.hidden) refresh();
  });
  document.addEventListener("click", event => {
    if (event.target.closest?.("a[href='/cdn-cgi/access/logout']")) return leave();
    if (accountTools && event.target.closest?.("#manage-ids, #account")) {
      forget();
      managingIDs = true;
    }
  }, true);
  // ID reuses this dialog for publishing. Only recheck account actions,
  // and never retain the former viewer or revive a signed-out session.
  accountTools?.addEventListener("close", () => {
    if (!managingIDs || accountTools.open) return;
    managingIDs = false;
    if (!document.hidden) refresh();
  });
  if (!document.hidden) refresh();
})();
`;

export function mailPanelScript(enabled = true) {
  return new Response(enabled ? script : "void 0;", { headers: {
    "content-type": "text/javascript; charset=utf-8",
    "cache-control": "private, no-store",
    "x-content-type-options": "nosniff",
    "cross-origin-resource-policy": "same-origin",
  } });
}
