// Private authenticated host only. Rules can change how an additional
// request is presented, never who can grant it or which effects exist.
import { rideAlongPolicy } from "./conditions.mjs";

const mounted = new WeakMap();
const decisions = { separate: "Ask separately", share: "Allow a shared prompt", block: "Block the request" };
const fields = {
  app: "App", publisher: "Publisher", op: "Operation", ref: "Graph reference", namespace: "Namespace",
  path: "Path", purpose: "Purpose", maxUses: "Uses", expires: "Expiry (Unix ms)", currency: "Currency",
  rateType: "Currency rate type", rateLimit: "Operations", rateWindowMs: "Rate window (ms)",
  cap: "Amount per transaction", cumulativeCap: "Total amount", capabilities: "Any capability",
};

function describe(node) {
  if (node.not) return "Exclude (" + describe(node.not) + ")";
  if (node.all || node.any) return "(" + (node.all ?? node.any).map(describe).join(node.all ? " and " : " or ") + ")";
  const op = ["is", "like", "lte", "gte"].find(key => Object.hasOwn(node, key));
  const relation = { is: "is", like: "matches", lte: "at most", gte: "at least" }[op];
  return fields[node.field] + " " + relation + " " + JSON.stringify(node[op]);
}

export function showRideConditions(region, settings, signal, owns = () => true) {
  const doc = region.ownerDocument;
  if (!doc.defaultView || doc.defaultView !== doc.defaultView.top || region === doc.body ||
      !doc.body?.contains(region) || !(signal instanceof AbortSignal) ||
      typeof settings?.read !== "function" || typeof settings.save !== "function") throw Error("trusted-host-required");
  mounted.get(region)?.();

  function add(parent, tag, text) {
    const node = doc.createElement(tag);
    if (text !== undefined) node.textContent = text;
    parent.append(node);
    return node;
  }
  function button(parent, label, click) {
    const action = add(parent, "button", label);
    action.type = "button";
    action.onclick = event => {
      if (event.isTrusted && !action.disabled && active() && !busy && panel.contains(action)) click();
    };
    return action;
  }
  function summary(parent, rule) {
    add(parent, "strong", decisions[rule.effect]);
    const text = add(add(parent, "p"), "bdi", describe(rule.when));
    text.style.overflowWrap = "anywhere";
  }

  const panel = doc.createElement("section");
  panel.setAttribute("aria-label", "Additional permission requests");
  add(panel, "h2", "Additional permission requests");
  add(panel, "p", "Each request gets its own prompt by default. A shared prompt still needs a choice for each request.");
  add(panel, "p", "Blocking takes priority over separate prompts. A rule can never give an app access.");
  const status = add(panel, "p");
  status.setAttribute("role", "status");
  const retry = button(panel, "Reload rules", () => void update());
  const content = add(panel, "div");
  let current, busy = false;
  const active = () => mounted.get(region) === close && !signal.aborted &&
    region.isConnected && panel.parentNode === region;

  function detach() {
    current?.signal.removeEventListener("abort", changed);
    current = undefined;
    content.replaceChildren();
  }
  function close() {
    signal.removeEventListener("abort", close);
    if (mounted.get(region) === close) mounted.delete(region);
    detach();
    panel.remove();
  }
  function changed() {
    if (!active()) return;
    detach();
    status.textContent = "Rules changed. Reload before editing.";
    retry.hidden = false;
  }

  async function update(rules) {
    if (!active() || busy) return;
    const previous = current;
    if (rules && (!previous || previous.signal.aborted)) return changed();
    busy = true;
    detach();
    retry.hidden = true;
    status.textContent = rules ? "Saving rules…" : "Loading rules…";
    try {
      const snapshot = rules ? await settings.save(previous, rules) : await settings.read();
      if (!active()) return;
      if (snapshot.signal.aborted || owns(snapshot.rideAlong.user) !== true) throw Error("wallet-changed");
      current = snapshot;
      current.signal.addEventListener("abort", changed, { once: true });
      status.textContent = rules ? "Rules saved." : "";
      draw();
    } catch {
      if (!active()) return;
      detach();
      status.textContent = rules ? "Could not confirm the save. Reload before editing." : "Could not load your rules.";
    } finally {
      busy = false;
      retry.hidden = false;
    }
  }

  function review(rule, index) {
    if (!current || current.signal.aborted) return changed();
    const removing = index !== undefined;
    const next = removing ? current.rules.filter((_, i) => i !== index) : [...current.rules, rule];
    // Also validate the combined depth and node count before asking for a signature.
    rideAlongPolicy({ user: current.rideAlong.user, rules: next });
    content.replaceChildren();
    add(content, "h3", removing ? "Remove this rule?" : "Review this rule");
    summary(content, rule);
    if (removing) add(content, "p", "Other matching rules will still apply.");
    add(content, "p", "Saving ends sessions that use the previous rules.");
    const confirm = button(content, removing ? "Remove rule" : "Save rule", () => void update(next));
    button(content, "Cancel", draw);
    status.textContent = "";
    confirm.focus();
  }

  function draw() {
    if (!current || current.signal.aborted) return changed();
    content.replaceChildren();
    const rules = current.rules;
    if (!rules.length) add(content, "p", "No rules saved.");
    else {
      const list = add(content, "ol");
      rules.forEach((rule, i) => {
        const row = add(list, "li");
        summary(row, rule);
        button(row, "Review removal of rule " + (i + 1), () => review(rule, i));
      });
    }
    if (rules.length >= 64) {
      add(content, "p", "Remove a rule before adding another.");
      return;
    }
    const editor = add(content, "fieldset");
    add(editor, "legend", "New rule");
    function control(parent, title, tag = "input") {
      const label = add(add(parent, "p"), "label", title);
      add(label, "br");
      const field = add(label, tag);
      field.setAttribute("aria-label", title);
      if (tag === "input") {
        field.maxLength = 256;
        field.autocomplete = "off";
        field.spellcheck = false;
      }
      return field;
    }
    function select(title, options) {
      const box = control(editor, title, "select");
      for (const [key, text] of Object.entries(options)) add(box, "option", text).value = key;
      return box;
    }
    const effect = select("Decision", decisions);
    const op = select("Operation", { "graph.get": "Read a graph object", "time.tick": "Receive clock ticks" });
    add(editor, "p", "Leave optional fields empty to match any value. All selected conditions must match.");
    const publisher = control(editor, "Publisher ID");
    const app = control(editor, "App ID");
    const namespace = control(editor, "Namespace");
    const path = control(editor, "Path pattern");
    add(editor, "p", "Use art/* for one level or art/** for the whole folder.");
    const exclude = control(editor, "Exclude matching paths");
    exclude.type = "checkbox";
    const uses = control(editor, "Maximum uses");
    uses.inputMode = "numeric";
    const advanced = add(editor, "details");
    add(advanced, "summary", "Purpose, expiry, currency and rate limits");
    add(advanced, "p", "Use verified attributes only. A missing attribute cannot allow sharing or waive a restriction.");
    const purpose = control(advanced, "Purpose");
    const expiry = control(advanced, "Latest expiry (UTC)");
    expiry.type = "datetime-local";
    const currency = control(advanced, "Currency ID");
    const cap = control(advanced, "Maximum per transaction in minor units");
    const total = control(advanced, "Maximum total in minor units");
    const rate = control(advanced, "Maximum operations per window");
    const window = control(advanced, "Minimum window in milliseconds");
    for (const input of [cap, total, rate, window]) input.inputMode = "numeric";

    button(editor, "Review rule", () => {
      const all = [{ field: "op", is: op.value }];
      for (const [field, input] of [["publisher", publisher], ["app", app], ["namespace", namespace],
        ["purpose", purpose], ["currency", currency]]) {
        if (input.value) all.push({ field, is: input.value });
      }
      if (exclude.checked && !path.value) {
        status.textContent = "Enter a path pattern to exclude.";
        return;
      }
      if (path.value) {
        const match = { field: "path", like: path.value };
        all.push(exclude.checked ? { not: match } : match);
      }
      if ((cap.value || total.value) && !currency.value) {
        status.textContent = "Enter a currency ID for the amount limits.";
        return;
      }
      if (!!rate.value !== !!window.value) {
        status.textContent = "Enter both the operation count and the window length.";
        return;
      }
      for (const [field, input, op] of [["maxUses", uses, "lte"], ["rateLimit", rate, "lte"],
        ["rateWindowMs", window, "gte"], ["cap", cap, "lte"], ["cumulativeCap", total, "lte"]]) {
        if (!input.value) continue;
        const money = field === "cap" || field === "cumulativeCap";
        if (!/^(0|[1-9][0-9]{0,38})$/.test(input.value) ||
            (!money && (!Number.isSafeInteger(Number(input.value)) || Number(input.value) < 1))) {
          status.textContent = "Check the whole number for " + fields[field].toLowerCase() + ".";
          return;
        }
        all.push({ field, [op]: money ? input.value : Number(input.value) });
      }
      if (expiry.validity.badInput || (expiry.value && expiry.valueAsNumber <= Date.now())) {
        status.textContent = "Choose a future expiry in UTC.";
        return;
      }
      if (expiry.value) all.push({ field: "expires", lte: expiry.valueAsNumber });
      try { review({ effect: effect.value, when: { all } }); }
      catch { status.textContent = "Check the rule values, path pattern and total number of conditions."; }
    });
  }

  if (!signal.aborted) {
    mounted.set(region, close);
    region.replaceChildren(panel);
    signal.addEventListener("abort", close, { once: true });
    void update();
  }
  return Object.freeze({ close });
}
