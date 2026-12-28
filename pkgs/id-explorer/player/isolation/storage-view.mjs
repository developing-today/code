// #32543. Private host module. No route, guest effect, URL parameters,
// credentials or ambient session lookup. Only the host may bind a session.
import { validPersonID } from "../../src/linked-ids.mjs";

const metrics = [
  ["storedBytes", "Stored bytes"], ["egressBytes", "Egress bytes"],
  ["replicaRequests", "Replica requests"], ["pinRequests", "Pin requests"],
  ["requestsPerMinute", "Requests per minute", "requests"],
  ["uploadsPerMinute", "Uploads per minute", "uploads"],
];
const mounted = new WeakMap();
const graph = s => typeof s === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(s);
const principal = id => validPersonID(id) ||
  (typeof id === "string" && id.startsWith("group:") && graph(id.slice(6)));
const natural = n => Number.isSafeInteger(n) && n >= 0 && !Object.is(n, -0);
function check(ok) { if (!ok) throw Error("storage-view-unavailable"); }
function limits(values) {
  return Object.freeze(Object.fromEntries(metrics.map(([key]) => {
    const value = values[key];
    check(natural(value));
    return [key, value];
  })));
}

// Keep this closure on the authenticated side of the host boundary.
// The signer approves only server-reconstructed records. Both the live
// role and expected policy are checked again after approval yields.
export function storageClient(allowances, { session, current, signal, operator, approve, now = Date.now }) {
  const live = () => check(!signal.aborted && current(session) === true);
  const read = kind => id => {
    live();
    return allowances[kind](session, id);
  };
  const client = { account: read("account"), namespace: read("namespace") };
  if (operator !== undefined) {
    check(typeof operator === "string" && /^[a-f0-9]{64}$/.test(operator) && typeof approve === "function");
    client.head = account => {
      live();
      check(account === null || principal(account));
      const head = allowances.head(session, account);
      return head && Object.freeze({ id: head.id, limits: head.record.limits && limits(head.record.limits) });
    };
    client.configure = async ({ account, namespace, previous, limits: values, version }, attempt) => {
      function authorized() {
        check(!attempt.aborted && graph(version) && (previous === null || graph(previous)));
        const head = client.head(account);
        check((head?.id ?? null) === previous);
        check((account === null ? head?.id : client.account(account).version) === version);
        if (namespace !== null) check(graph(namespace) && client.namespace(namespace).account === account);
        return true;
      }
      authorized();
      check(values !== null || (account !== null && client.account(account).scope === "account"));
      const record = Object.freeze({ actor: operator, account, previous, at: now(),
        limits: values === null ? null : limits(values) });
      const signature = await approve(record, attempt);
      authorized();
      const receipt = await allowances.configure({ record, signature }, authorized);
      live();
      check(graph(receipt.id));
      return receipt.id;
    };
  }
  return Object.freeze(client);
}

function report(row, kind, id, own) {
  const { account, namespace, accountUsage, usage, rate, scope, version, windowMs, asOf } = row;
  check(principal(account) && (!own || account === own) && graph(version) &&
    (kind === "account" ? account === id && namespace === null : namespace === id) &&
    ["default", "account"].includes(scope) && natural(asOf) && asOf <= 8640000000000000 &&
    natural(windowMs) && windowMs > 0 && natural(rate.requests) && natural(rate.uploads));
  const rows = metrics.map(([key, label, counter]) => {
    const total = counter ? rate[counter] : accountUsage[key];
    const local = counter ? null : usage[key];
    check(natural(total) && (counter || natural(local)));
    return { key, label, total, local };
  });
  return { account, namespace, limits: limits(row.limits), scope, version, windowMs, asOf, rows };
}

function duration(ms) {
  for (const [size, unit] of [[3600000, "hour"], [60000, "minute"], [1000, "second"], [1, "millisecond"]])
    if (ms % size === 0) return ms / size + " " + unit + (ms === size ? "" : "s");
}

export function showStorageUsage(region, { client, current, signal, account, operator = false }) {
  mounted.get(region)?.();
  const doc = region.ownerDocument;
  check(doc.defaultView && doc.defaultView === doc.defaultView.top && doc.body?.contains(region) &&
    region !== doc.body && region.isConnected && signal instanceof AbortSignal && !signal.aborted &&
    current() === true && principal(account) && typeof operator === "boolean");
  if (operator) check(typeof client.configure === "function" && typeof client.head === "function");
  const add = (parent, tag, value) => {
    const node = doc.createElement(tag);
    if (value !== undefined) node.textContent = value;
    parent.append(node);
    return node;
  };
  const panel = doc.createElement("section");
  panel.setAttribute("aria-label", "Storage usage");
  panel.style.overflowWrap = "anywhere";
  add(panel, "h2", operator ? "Review publisher storage" : "Your storage");
  const search = add(panel, "div");
  const status = add(panel, "p");
  status.setAttribute("role", "status");
  const results = add(panel, "div");
  let ticket, selection = ["account", account], publisher = account;
  function close() {
    ticket?.abort();
    doc.removeEventListener("visibilitychange", visibility);
    signal.removeEventListener("abort", close);
    if (mounted.get(region) === close) mounted.delete(region);
    panel.remove();
  }
  function live(attempt) {
    if (attempt !== ticket || attempt?.signal.aborted || mounted.get(region) !== close) return false;
    try {
      if (region.isConnected && panel.parentNode === region && !signal.aborted && current() === true)
        return doc.visibilityState === "visible";
    } catch { /* Invalidate the entire session. */ }
    close();
    return false;
  }
  function button(parent, text, run) {
    const node = add(parent, "button", text);
    node.type = "button";
    node.style.minHeight = "2.75rem";
    node.onclick = event => {
      if (event.isTrusted && !node.disabled && panel.contains(node) && live(ticket)) run(node);
    };
    return node;
  }
  function input(parent, title, value = "") {
    const label = add(parent, "label", title);
    label.style.display = "block";
    const box = add(label, "input");
    box.style.cssText = "display:block;box-sizing:border-box;width:100%;max-width:32rem;min-height:2.5rem";
    box.autocomplete = "off";
    box.spellcheck = false;
    box.maxLength = 100;
    box.value = value;
    return box;
  }
  function view(r) {
    add(results, "h3", r.namespace ? "Namespace usage" : "Account usage");
    add(add(results, "p", "Account "), "bdi", r.account);
    if (r.namespace) add(add(results, "p", "Namespace "), "bdi", r.namespace);
    const instant = new Date(r.asOf).toISOString();
    add(add(results, "p", "Measured at "), "time", instant).dateTime = instant;
    add(results, "p", "Storage is current. Egress, replica and pin requests cover the last " + duration(r.windowMs) + ".");
    add(results, "p", (r.scope === "default" ? "Default limits" : "Account limits") +
      " apply across all namespaces of this account or group.");
    const list = add(results, "dl");
    for (const { key, label, total, local } of r.rows) {
      const max = r.limits[key];
      add(list, "dt", label);
      const value = add(list, "dd");
      if (r.namespace && local !== null) add(value, "div", "This namespace uses " + local);
      const state = total > max ? "Over by " + (total - max) : total === max ? "At limit" : (max - total) + " remaining";
      add(value, "div", "Account uses " + total + " of " + max + ". " + state + ".");
    }
  }
  async function edit(r, defaults) {
    const attempt = ticket;
    if (!live(attempt)) return;
    const account = defaults ? null : r.account;
    try {
      const head = await client.head(account);
      if (!live(attempt)) return;
      const values = defaults ? limits(head.limits) : r.limits;
      const version = defaults ? head.id : r.version, previous = head?.id ?? null;
      const namespace = defaults ? null : r.namespace;
      check(graph(version) && (previous === null || graph(previous)));
      const editor = doc.createElement("fieldset");
      editor.style.minWidth = "0";
      add(editor, "legend", defaults ? "Default limits for accounts without an override" : "Limits for " + account);
      add(editor, "p", "Use whole numbers. Zero blocks new usage of that resource.");
      const controls = metrics.map(([key, label]) => {
        const box = input(editor, label, String(values[key]));
        box.inputMode = "numeric";
        return [key, box];
      });
      function review(reset) {
        const next = {};
        if (!reset) for (const [key, box] of controls) {
          if (!/^(0|[1-9][0-9]{0,15})$/.test(box.value) || !natural(Number(box.value))) {
            box.setAttribute("aria-invalid", "true");
            box.focus();
            status.textContent = "Enter a whole number from 0 to 9007199254740991.";
            return;
          }
          box.removeAttribute("aria-invalid");
          next[key] = Number(box.value);
        }
        const summary = doc.createElement("div");
        add(summary, "h3", defaults ? "Change default limits" : reset ? "Restore default limits" : "Change account limits");
        add(summary, "p", defaults ? "All accounts without an override will use these limits." : account);
        if (reset) add(summary, "p", "Remove the override and follow the current defaults for all six limits.");
        else {
          const list = add(summary, "ul");
          for (const [key, label] of metrics) add(list, "li", label + " from " + values[key] + " to " + next[key]);
        }
        const command = reset ? "Sign and restore defaults" : defaults ? "Sign and save defaults" :
          "Sign and save account limits";
        button(summary, command, () => { void refresh(selection,
          { account, namespace, previous, version, limits: reset ? null : Object.freeze(next) }); });
        const back = button(summary, "Back to editing", () => {
          results.replaceChildren(editor);
          controls[0][1].focus();
        });
        button(summary, "Cancel", () => { void refresh(selection); });
        results.replaceChildren(summary);
        back.focus();
      }
      button(editor, "Review changes", () => review(false));
      if (!defaults && r.scope === "account") button(editor, "Restore defaults", () => review(true));
      button(editor, "Cancel", () => { void refresh(selection); });
      results.replaceChildren(editor);
      status.textContent = "Review the scope and limits before signing.";
      controls[0][1].focus();
    } catch {
      if (live(attempt)) status.textContent = "Limit settings unavailable. Refresh usage to try again.";
    }
  }
  async function refresh([kind, id], change) {
    ticket?.abort();
    const attempt = ticket = new AbortController();
    results.replaceChildren();
    if (!live(attempt)) return;
    status.textContent = change ? "Waiting for operator approval." : "Loading usage.";
    try {
      // A publisher can explicitly select a group. The authenticated
      // service checks membership again for each read. Namespace results
      // must belong to the last account actually opened by this viewer.
      check(kind === "account" ? principal(id) && (operator || account === id || id.startsWith("group:")) : graph(id));
      if (change) {
        const saved = await client.configure(Object.freeze(change), attempt.signal);
        if (!live(attempt)) return;
        check(graph(saved));
      }
      const raw = await client[kind](id);
      if (!live(attempt)) return;
      const r = report(raw, kind, id, operator ? null : kind === "account" ? id : publisher);
      if (kind === "account") publisher = r.account;
      selection = [kind, id];
      view(r);
      if (operator) {
        button(results, "Edit account limits", () => { void edit(r, false); });
        button(results, "Edit default limits", () => { void edit(r, true); });
      }
      status.textContent = change ? "Limits saved. Usage refreshed." : "Usage refreshed.";
    } catch {
      if (!live(attempt)) return;
      results.replaceChildren();
      status.textContent = change ? "Save could not be confirmed. Refresh usage before retrying." :
        "Usage unavailable. Check the identifier or refresh.";
    }
  }
  function visibility() {
    if (doc.visibilityState === "visible") void refresh(selection);
    else { ticket?.abort(); results.replaceChildren(); status.textContent = ""; }
  }
  if (operator) {
    const id = input(search, "Account or group ID", account);
    button(search, "View account", () => { void refresh(["account", id.value]); });
  } else {
    button(search, "View account", () => { void refresh(["account", account]); });
    const group = input(search, "Publisher group ID");
    button(search, "View group", () => { void refresh(["account", group.value]); });
    add(search, "p", "Open a group you publish for to see its namespaces. View account returns to your own usage.");
  }
  const id = input(search, "Namespace ID");
  button(search, "View namespace", () => { void refresh(["namespace", id.value]); });
  button(search, "Refresh usage", () => { void refresh(selection); });
  region.replaceChildren(panel);
  mounted.set(region, close);
  signal.addEventListener("abort", close, { once: true });
  doc.addEventListener("visibilitychange", visibility);
  return Object.freeze({ ready: refresh(selection), close });
}
