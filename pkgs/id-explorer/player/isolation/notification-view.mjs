// Private top-level harness only. Mount once per authenticated wallet.
import { transactionNotifications } from "./notification-policy.mjs";

const mounted = new WeakMap();
let group = 0;

export function showTransactionNotifications(region, { user, label, signal, store }) {
  const doc = region.ownerDocument;
  if (!doc.defaultView || doc.defaultView !== doc.defaultView.top || region === doc.body ||
      !doc.body?.contains(region) || !(signal instanceof AbortSignal)) throw Error("trusted-host-required");
  mounted.get(region)?.();
  const lifetime = new AbortController();
  const policy = transactionNotifications({ user, store, signal: lifetime.signal });
  function add(parent, tag, text) {
    const node = doc.createElement(tag);
    if (text !== undefined) node.textContent = text;
    parent.append(node);
    return node;
  }
  const panel = doc.createElement("section");
  panel.setAttribute("aria-label", "Transaction notifications");
  add(panel, "h2", "Transaction notifications");
  if (typeof label === "string") {
    const name = label.slice(0, 128).replace(/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/gu, " ");
    add(add(panel, "p", "Account "), "bdi", name);
  }
  const status = add(panel, "p");
  status.setAttribute("role", "status");
  const controls = add(panel, "div");
  const master = add(controls, "label");
  const enabled = add(master, "input");
  enabled.type = "checkbox";
  master.append(" Enable transaction notifications");
  const classes = add(controls, "fieldset");
  add(classes, "legend", "Notify me about");
  const name = "transaction-notifications-" + ++group;
  const options = new Map();
  for (const [value, text] of [
    ["all", "All transactions"], ["failures", "Failures only"],
    ["multi-stage", "Multi-stage transactions"], ["offline-party", "Transactions with an offline party"],
  ]) {
    const item = add(add(classes, "p"), "label");
    const choice = add(item, "input");
    choice.type = "radio";
    choice.name = name;
    choice.value = value;
    item.append(" " + text);
    options.set(value, choice);
  }
  const shared = store?.signed === true;
  if (shared) add(controls, "p", "A signed choice applies in both ID and PM on refresh.");
  const save = add(controls, "button", shared ? "Sign and save preferences" : "Save preferences");
  const retry = add(panel, "button", "Reload preferences");
  save.type = retry.type = "button";
  let current;
  const active = () => mounted.get(region) === close && !lifetime.signal.aborted &&
    region.isConnected && panel.parentNode === region;
  function close() {
    lifetime.abort();
    signal.removeEventListener("abort", close);
    if (mounted.get(region) === close) mounted.delete(region);
    panel.remove();
  }
  function edit() {
    if (!active() || !current || enabled.disabled) return;
    classes.disabled = !enabled.checked;
    save.disabled = !(shared && current.revision === 0) &&
      enabled.checked === current.enabled && options.get(current.mode).checked;
    status.textContent = save.disabled ? "" : "Unsaved changes.";
  }
  enabled.onchange = classes.onchange = edit;
  async function apply(writing) {
    if (!active()) return;
    retry.hidden = true;
    enabled.disabled = classes.disabled = save.disabled = true;
    status.textContent = writing ? "Saving preferences…" : "Loading preferences…";
    try {
      const result = writing ? await policy.save(current, {
        enabled: enabled.checked, mode: [...options].find(([, node]) => node.checked)[0],
      }) : await policy.read();
      if (!active()) return;
      current = result;
      enabled.checked = current.enabled;
      options.get(current.mode).checked = true;
      classes.disabled = !current.enabled;
      enabled.disabled = controls.hidden = false;
      if (shared && current.revision === 0) save.disabled = false;
      status.textContent = writing ? "Preferences saved." :
        shared && current.revision === 0 ? "Using this device’s choice until you sign." : "";
    } catch {
      if (!active()) return;
      current = undefined;
      controls.hidden = true;
      retry.hidden = false;
      status.textContent = writing ? "Could not confirm the save. Reload your preferences." :
        "Could not load your preferences.";
    }
  }
  save.onclick = event => {
    if (event.isTrusted && !save.disabled) void apply(true);
  };
  retry.onclick = event => {
    if (event.isTrusted && !retry.hidden) void apply(false);
  };
  controls.hidden = true;
  if (!signal.aborted) {
    mounted.set(region, close);
    signal.addEventListener("abort", close, { once: true });
    region.replaceChildren(panel);
    void apply(false);
  }
  return Object.freeze({ close });
}
