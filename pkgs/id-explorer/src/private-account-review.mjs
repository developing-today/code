// Private builds only. The host pins both origins and supplies a live
// account lease. Public app shells do not import or enable this entry.
import { mountAccountReview } from "./account-review.mjs";
import { takedownTransport } from "./account-takedown-transport.mjs";

export function installPrivateReview({ origins, host, current, signal }) {
  const denied = () => Error("Private review unavailable");
  for (const origin of [origins.pm, origins.id]) {
    const parsed = new URL(origin);
    if (parsed.protocol !== "https:" || parsed.origin !== origin) throw denied();
  }
  const app = ["pm", "id"].find(key => origins[key] === location.origin);
  if (!app || origins.pm === origins.id || location.protocol !== "https:" ||
      window !== window.top || !(signal instanceof AbortSignal) || signal.aborted ||
      typeof current !== "function") throw denied();
  const nav = document.querySelector(app === "pm" ? "body > header.top" : "body > header > .bar");
  if (!nav || nav.querySelector("[data-private-review]")) throw denied();
  const { actor, namespace, era } = host.principal();
  if (!actor || !namespace || era == null) throw denied();
  const pinned = Object.freeze({ actor, namespace, era });
  const lifetime = new AbortController();
  const options = { signal: lifetime.signal };
  const entry = document.createElement("button");
  entry.type = "button";
  entry.dataset.privateReview = app;
  entry.textContent = "Review";
  entry.setAttribute("aria-haspopup", "dialog");

  let active;
  function dismiss() {
    if (!active) return;
    const { dialog, view } = active;
    active = undefined;
    view.abort();
    dialog.close();
    dialog.remove();
  }
  function detach() {
    lifetime.abort();
    signal.removeEventListener("abort", detach);
    dismiss();
    entry.remove();
  }
  function principal() {
    try {
      const p = host.principal();
      if (!signal.aborted && !lifetime.signal.aborted && nav.isConnected &&
          p.actor === actor && p.namespace === namespace && p.era === era &&
          current(app, pinned) === true) return pinned;
    } catch { /* unavailable or withdrawn */ }
    detach();
    throw denied();
  }
  principal();
  signal.addEventListener("abort", detach, { once: true });
  window.addEventListener("pagehide", detach, options);
  window.addEventListener("hashchange", dismiss, options);
  window.addEventListener("popstate", dismiss, options);
  entry.addEventListener("click", async () => {
    if (active) return;
    const dialog = document.createElement("dialog");
    const view = new AbortController();
    try {
      principal();
      const root = document.createElement("div");
      const close = document.createElement("button");
      close.type = "button";
      close.textContent = "Close review";
      dialog.dataset.accountUi = "";
      dialog.className = "private-review-page";
      dialog.setAttribute("aria-label", app === "pm" ? "PM review" : "ID review");
      dialog.append(close, root);
      active = { dialog, view };
      const events = { signal: view.signal };
      close.addEventListener("click", dismiss, events);
      dialog.addEventListener("close", dismiss, events);
      document.body.append(dialog);
      dialog.showModal();
      function reader() {
        view.signal.throwIfAborted();
        return principal();
      }
      await mountAccountReview(root, {
        app, signal: view.signal,
        host: { ...host, principal: reader, ...takedownTransport(reader) },
      });
    } catch {
      if (!view.signal.aborted) detach();
    }
  }, options);
  nav.append(entry);
  return detach;
}
