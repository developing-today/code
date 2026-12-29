// Web host only. Call from the trusted top-level document before creating
// the guest worker. No app-provided HTML, CSS, focus management or timers.
import { paymentLabel } from "./currency-scope.mjs";

const day = 86_400_000;
const describe = key => paymentLabel(key) ??
  (key === "time.tick" ? "Receive clock ticks" : "Read public graph object " + key);
const clean = text => text.slice(0, 512).replace(/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/gu, " ");

export function launchDialog(surface) {
  const doc = surface.ownerDocument;
  if (doc.defaultView !== doc.defaultView.top || surface === doc.body || !surface.isConnected)
    throw Error("trusted-host-required");

  return (model, signal) => new Promise((resolve, reject) => {
    if (signal.aborted) return resolve(null);
    if (doc.querySelector("dialog:modal")) return reject(Error("prompt-pending"));
    const dialog = doc.createElement("dialog");
    dialog.setAttribute("aria-label", "App permissions");
    dialog.style.cssText = "max-inline-size:min(32rem,85vw);max-block-size:80vh;overflow:auto;overflow-wrap:anywhere";
    function add(parent, tag, text) {
      const node = doc.createElement(tag);
      if (text !== undefined) node.textContent = text;
      parent.append(node);
      return node;
    }
    add(dialog, "h2", model.reason === "first" ? "App permissions" :
      model.reason === "expired" ? "Permission grant expired" :
      model.reason === "withdrawn" ? "Previous access withdrawn" :
      model.reason === "changed" ? "Permissions changed" : "Review permissions again");
    add(dialog, "p", "App " + model.app + " · Publisher " + model.publisher);
    if (model.recipient) {
      add(dialog, "p", "App identity " + model.recipient.app);
      add(dialog, "p", "World " + model.recipient.world + " · Path /" + model.recipient.path.join("/"));
    }
    add(dialog, "small", "Verified build " + model.buildSha256);
    if (model.explanation) {
      const quote = add(dialog, "aside");
      quote.style.cssText = "border-inline-start:3px solid currentColor;padding-inline-start:1em;margin-block:1em";
      add(quote, "strong", "Explanation from the app");
      add(add(quote, "p"), "bdi", clean(model.explanation));
    }
    if (model.libraries.length) {
      add(dialog, "h3", "Pinned privileged libraries");
      for (const library of model.libraries) add(dialog, "p", library);
    }
    const details = (key, bounds) => describe(key) + (bounds?.[key] ? " · " + bounds[key] : "");
    const boxes = new Map(), uses = new Map(), charges = new Map();
    function toggles(parent, keys, checked) {
      for (const key of keys) {
        const label = add(add(parent, "p"), "label");
        const input = add(label, "input");
        input.type = "checkbox";
        input.checked = checked;
        boxes.set(key, input);
        add(label, "span", details(key, model.limits));
        const limits = model.charges?.[key];
        if (limits) {
          const fields = ["per_tx", "total"].map((field, index) => {
            const input = add(add(parent, "label", (index ? "Total limit for " : "Per charge limit for ") +
              limits.currency + " "), "input");
            input.type = "text";
            input.inputMode = "numeric";
            input.pattern = "[1-9][0-9]{0,38}";
            input.required = true;
            input.value = limits[field];
            return input;
          });
          charges.set(key, fields);
        }
        const bound = model.uses?.[key];
        if (bound) {
          const count = add(add(parent, "label", "Uses per run for " + describe(key) + " "), "input");
          count.type = "number";
          count.min = "1";
          count.required = true;
          count.max = String(bound.max);
          count.value = String(bound.value);
          uses.set(key, count);
        }
      }
    }
    if (model.added.length) {
      add(dialog, "h3", model.reason === "first" ? "Requested access" : "Added access");
      toggles(dialog, model.added, false);
    }
    if (model.removed.length) {
      add(dialog, "h3", "Removed access");
      for (const key of model.removed) add(dialog, "p", details(key, model.previousLimits));
    }
    if (model.retained.length) {
      const retained = add(dialog, "details");
      // A prior one-run choice is history. Never preselect it under
      // the new default period or hide that choice in a folded group.
      retained.open = !!model.previousOnce;
      const label = model.previousOnce ? "Allowed for one run" : "Previously allowed";
      add(retained, "summary", label + " (" + model.retained.length + ")");
      toggles(retained, model.retained, !model.previousOnce);
    }
    const changes = model.laterChanges;
    if (changes && (changes.added.length || changes.removed.length || changes.restrictionChanged)) {
      add(dialog, "h3", "Changes to requests during use");
      add(dialog, "p", "These changes do not grant access.");
      if (changes.restrictionChanged) add(dialog, "strong", model.noAdditional ?
        "The app can no longer ask for additional access." : "The app can now ask for additional access.");
      for (const key of changes.removed)
        add(dialog, "p", "No longer declared for later · " + details(key, model.previousLimits));
      for (const key of changes.added)
        add(dialog, "p", "Newly declared for later · " + details(key, model.limits));
    }
    if (!model.noAdditional) add(dialog, "p",
      "Additional requests follow your permission rules. Declared for later requests " + model.laterCount + ".");
    else if (!changes?.restrictionChanged) add(dialog, "p", "This app cannot ask for additional access.");
    const label = add(dialog, "label", "Allow access for ");
    const period = add(label, "select");
    const days = model.windowMs / day;
    add(period, "option", days + (days === 1 ? " day" : " days")).value = "default";
    if (days > 1) add(period, "option", "1 day").value = String(day);
    add(period, "option", "Only this run").value = "once";
    if (model.walletLifetime)
      add(period, "option", "Until I revoke on this wallet").value = "wallet-until-revoked";
    else add(period, "option", "Until I revoke or sign out").value = "until-revoked";
    if (!boxes.size) label.hidden = true;
    const actions = add(dialog, "p");
    const deny = add(actions, "button", "Open without access");
    deny.autofocus = true;
    const accept = add(actions, "button", "Open with selected access");
    accept.hidden = !boxes.size;
    const inert = surface.inert, filter = surface.style.filter;
    let finished = false;
    function finish(answer, error) {
      if (finished) return;
      finished = true;
      signal.removeEventListener("abort", dismiss);
      if (dialog.open) dialog.close();
      dialog.remove();
      surface.inert = inert;
      surface.style.filter = filter;
      if (error) reject(error);
      else resolve(answer);
    }
    function dismiss() { finish(null); }
    deny.onclick = event => { if (event.isTrusted) dismiss(); };
    dialog.oncancel = event => {
      event.preventDefault();
      if (event.isTrusted) dismiss();
    };
    dialog.onclose = () => { if (!dialog.open) finish(null, Error("prompt-closed")); };
    accept.onclick = event => {
      if (!event.isTrusted) return;
      const selected = [...boxes].filter(([, input]) => input.checked).map(([key]) => key);
      const limits = selected.filter(key => uses.has(key));
      for (const key of limits) if (!uses.get(key).reportValidity()) return;
      const choices = Object.fromEntries(limits.map(key => [key, uses.get(key).valueAsNumber]));
      for (const key of selected.filter(key => charges.has(key))) {
        const [per, total] = charges.get(key);
        per.setCustomValidity("");
        total.setCustomValidity("");
        if (!per.reportValidity() || !total.reportValidity()) return;
        const max = model.charges[key];
        if (BigInt(per.value) > BigInt(max.per_tx)) per.setCustomValidity("Exceeds the charge limit.");
        if (BigInt(total.value) > BigInt(max.total) || BigInt(total.value) < BigInt(per.value))
          total.setCustomValidity("Use a total from the charge limit to " + max.total + ".");
        if (!per.reportValidity() || !total.reportValidity()) return;
        choices[key] = { per_tx: per.value, total: total.value };
      }
      finish({
        selected, ...(Object.keys(choices).length && { uses: choices }),
        duration: period.value === String(day) ? day : period.value,
      });
    };
    signal.addEventListener("abort", dismiss, { once: true });
    try {
      surface.inert = true;
      surface.style.filter = "brightness(55%)";
      doc.body.append(dialog);
      dialog.showModal();
    } catch (error) { finish(null, error); }
  });
}
