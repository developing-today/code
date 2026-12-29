// Private host surface. Give it the authenticated wallet's launch policy
// and a session lifetime. Neither the view nor the policy enters the worker.
import { paymentLabel } from "./currency-scope.mjs";
import { showRideConditions } from "./condition-view.mjs";

const mounted = new WeakMap();

export function showLaunchGrants(region, policy, signal, settings, grantSignal = signal, kept) {
  const doc = region.ownerDocument;
  if (!doc.defaultView || doc.defaultView !== doc.defaultView.top || region === doc.body || !doc.body?.contains(region) ||
      !region.isConnected || !(signal instanceof AbortSignal) || !(grantSignal instanceof AbortSignal) ||
      (settings && typeof policy.owns !== "function")) throw Error("trusted-host-required");
  mounted.get(region)?.();

  function add(parent, tag, text) {
    const node = doc.createElement(tag);
    if (text !== undefined) node.textContent = text;
    parent.append(node);
    return node;
  }
  function date(parent, ms) {
    const instant = new Date(ms);
    if (!Number.isFinite(instant.getTime())) return add(parent, "span", "Outside calendar range");
    add(parent, "time", instant.toLocaleString()).dateTime = instant.toISOString();
  }
  function scope(list, key) {
    if (paymentLabel(key)) return add(list, "li", paymentLabel(key));
    if (key === "time.tick") return add(list, "li", "Receive clock ticks");
    const item = add(list, "li", "Read public graph object ");
    const code = add(item, "code");
    for (let start = 0; start < key.length; start += 16) {
      if (start) add(code, "wbr");
      code.append(key.slice(start, start + 16));
    }
  }

  const panel = doc.createElement("section");
  panel.setAttribute("aria-label", "Standing app permissions");
  add(panel, "h2", policy.saved ? "App access on this wallet" : "App access in this session");
  const reload = add(panel, "button", "Refresh permissions");
  reload.type = "button";
  const status = add(panel, "p");
  status.setAttribute("role", "status");
  const rows = add(panel, "div");
  let timer, unsubscribe, stopKept, rules, editor, operation = 0, page = 0;
  const savedTimers = new Map();
  function clearSaved() {
    ++page;
    for (const delay of savedTimers.values()) clearTimeout(delay);
    savedTimers.clear();
  }
  const active = () => mounted.get(region) === close && !signal.aborted &&
    region.isConnected && panel.parentNode === region;

  function close() {
    clearTimeout(timer);
    clearSaved();
    unsubscribe?.();
    stopKept?.();
    signal.removeEventListener("abort", close);
    grantSignal.removeEventListener("abort", retire);
    editor?.close();
    rules?.remove();
    doc.removeEventListener("visibilitychange", refresh);
    if (mounted.get(region) === close) mounted.delete(region);
    panel.remove();
  }

  // A saved policy retires its connected session. Keep the wallet editor
  // available, but never display the old session as current authority.
  function retire() {
    if (!active()) return;
    ++operation;
    clearTimeout(timer);
    clearSaved();
    unsubscribe?.();
    stopKept?.();
    reload.hidden = true;
    rows.replaceChildren();
    status.textContent = "Reopen this wallet to review app permissions.";
  }

  function draw(grant, target = rows, saved = false) {
    const article = add(target, "article");
    add(add(article, "h3"), "bdi", grant.app);
    add(add(article, "p", "Published by "), "bdi", grant.publisher);
    const scopes = add(article, "ul");
    for (const key of grant.selected) {
      scope(scopes, key);
      if (grant.limits?.[key]) add(scopes.lastElementChild, "p", grant.limits[key]);
      if (grant.scopeUses?.[key] !== undefined)
        add(scopes.lastElementChild, "p", "Attempts in successful launches · " + grant.scopeUses[key]);
    }
    if (grant.maxUses) {
      add(article, "p", "Extra access kept during use. Maximum " + grant.maxUses +
        (grant.maxUses === 1 ? " attempt." : " attempts across sessions."));
      if (grant.warning) add(article, "strong", "This access exceeded the app’s declaration.");
    } else add(article, "p", grant.noAdditional ? "This app cannot request additional access." :
      "Additional requests follow your permission rules.");

    if (grant.capability) {
      const evidence = add(article, "details");
      add(evidence, "summary", "Signed usage records");
      add(evidence, "p", "Capability " + grant.capability);
      add(evidence, "p", "Latest use " + grant.lastRecord);
    }
    const facts = add(article, "dl");
    add(facts, "dt", "Access expires");
    const expiry = add(facts, "dd");
    const until = grant.activeUntil ?? grant.expires;
    if (until === null) expiry.textContent = "When you revoke it";
    else date(expiry, until);
    add(facts, "dt", grant.maxUses ? "Attempts used" : "Successful launches with this grant");
    add(facts, "dd", String(grant.uses));
    add(facts, "dt", grant.maxUses ? "Last attempt" : "Last successful launch");
    const last = add(facts, "dd");
    if (grant.lastUsed === null) last.textContent = "None yet";
    else date(last, grant.lastUsed);

    const button = add(article, "button", "Revoke access");
    button.type = "button";
    button.setAttribute("aria-label", "Revoke access for " + grant.app + " by " + grant.publisher);
    button.onclick = async event => {
      if (!event.isTrusted || button.disabled || !active() || !rows.contains(button)) return;
      button.disabled = true;
      const ticket = ++operation;
      status.textContent = "Revoking access…";
      let message;
      try {
        const revoke = grant.maxUses ? kept.revoke : saved ? policy.revokeSaved : policy.revoke;
        const removed = await revoke(grant.publisher, grant.app, grant.id, grant.selected[0]);
        message = removed ? "Grant revoked." : "This grant has changed or expired.";
      } catch {
        // The policy withdraws authority before attempting durable storage.
        message = saved ? "Could not confirm the saved permission change. Refresh to check." :
          "Access removed from this session. The revocation record could not be saved.";
      }
      if (!active() || ticket !== operation) return;
      refresh();
      status.textContent = message;
      reload.focus();
    };
  }

  async function showSaved(target, cursor, source = policy) {
    clearTimeout(savedTimers.get(source));
    const ticket = page;
    const current = () => active() && !grantSignal.aborted && page === ticket && rows.contains(target);
    target.replaceChildren();
    add(target, "p", "Checking saved permissions…");
    try {
      const { grants, next } = await source.saved(cursor);
      if (!current()) return;
      target.replaceChildren();
      add(target, "h3", source === kept ? "Kept during use" : "Saved permissions from other sessions");
      if (!grants.length) add(target, "p", next || cursor ? "No active entries on this page." :
        "No other saved permissions.");
      let expiry = Infinity;
      for (const grant of grants) {
        draw(grant, target, true);
        expiry = Math.min(expiry, grant.refreshInMs ?? grant.expiresInMs ?? Infinity);
      }
      if (Number.isFinite(expiry)) savedTimers.set(source, setTimeout(refresh, Math.min(expiry, 2_147_483_647)));
      if (next) {
        const more = add(target, "button", source === kept ? "Next kept permissions" : "Next saved permissions");
        more.type = "button";
        more.onclick = event => {
          if (event.isTrusted && current() && target.contains(more)) showSaved(target, next, source);
        };
      }
    } catch {
      if (current()) target.textContent = "Saved permissions unavailable. Refresh to try again.";
    }
  }

  function refresh() {
    if (!active()) return close();
    if (grantSignal.aborted) return retire();
    clearTimeout(timer);
    clearSaved();
    rows.replaceChildren();
    const grants = policy.list();
    if (!grants.length && !policy.saved) add(rows, "p", "No standing app permissions.");
    if (grants.length && policy.saved) add(rows, "h3", "Open in this session");
    let next = Infinity;
    for (const grant of grants) {
      draw(grant);
      next = Math.min(next, grant.refreshInMs ?? grant.expiresInMs ?? Infinity);
    }
    if (policy.saved) showSaved(add(rows, "section"));
    if (kept) showSaved(add(rows, "section"), null, kept);
    // The default 30 days exceeds the browser's largest timer delay.
    if (Number.isFinite(next)) timer = setTimeout(refresh, Math.min(next, 2_147_483_647));
  }
  reload.onclick = event => {
    if (!event.isTrusted || !active()) return;
    refresh();
    status.textContent = "Permissions refreshed.";
  };
  if (!signal.aborted) {
    mounted.set(region, close);
    region.replaceChildren(panel);
    signal.addEventListener("abort", close, { once: true });
    grantSignal.addEventListener("abort", retire, { once: true });
    if (settings) {
      rules = add(region, "div");
      editor = showRideConditions(rules, settings, signal, policy.owns);
    }
    doc.addEventListener("visibilitychange", refresh);
    unsubscribe = policy.subscribe(refresh);
    stopKept = kept?.subscribe(refresh);
    refresh();
  }
  return Object.freeze({ refresh, close });
}
