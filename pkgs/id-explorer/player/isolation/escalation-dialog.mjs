// Install in the trusted document hosting the app, never inside a guest.
// showModal uses the browser top layer. Execution is suspended separately
// by the host's pause/resume pair in escalation.mjs.
import { narrower, paymentKey, paymentLabel, paymentOp, paymentTerms } from "./currency-scope.mjs";
import { TERMINAL_SCOPE_LABELS } from "./escalation.mjs";

export function webEscalationPrompt(surface) {
  const doc = surface.ownerDocument;
  if (doc.defaultView !== doc.defaultView.top || surface === doc.body || !doc.body.contains(surface))
    throw Error("host surface required");
  const describe = scope => paymentOp(scope.op) ? paymentLabel(paymentKey(scope)) :
    TERMINAL_SCOPE_LABELS[scope.op] ? TERMINAL_SCOPE_LABELS[scope.op] :
    scope.op === "time.tick" ? "Receive clock ticks" : "Read graph object " + scope.ref;
  function add(parent, tag, value) {
    const element = doc.createElement(tag);
    if (value !== undefined) element.textContent = value;
    parent.append(element);
    return element;
  }
  return (model, signal) => new Promise((resolve, reject) => {
    if (signal.aborted) return resolve(null);
    if (doc.querySelector("dialog:modal")) return reject(Error("prompt-pending"));
    const dialog = doc.createElement("dialog"), rows = [];
    dialog.style.cssText = "max-inline-size:min(32rem,85vw);max-block-size:80vh;overflow:auto;overflow-wrap:anywhere";
    const opacity = surface.style.opacity, inert = surface.inert;
    let closed = false;
    function finish(choices) {
      if (closed) return;
      closed = true;
      signal.removeEventListener("abort", cancel);
      if (dialog.open) dialog.close();
      dialog.remove();
      surface.inert = inert;
      surface.style.opacity = opacity;
      resolve(choices);
    }
    function cancel() { finish(null); }
    try {
      dialog.setAttribute("aria-label", "App permissions");
      add(dialog, "h2", "Allow more permissions?");
      add(dialog, "p", model.app + " by " + model.publisher);
      add(dialog, "p", "Build " + model.buildSha256);
      for (const [zone, title] of [["askedFor", "Requested at launch"], ["canAskFor", "Declared for later"]]) {
        const details = add(dialog, "details");
        add(details, "summary", title);
        for (const scope of model.priv[zone]) {
          const limits = model.limits?.[paymentOp(scope.op) ? paymentKey(scope) : scope.ref ?? scope.op];
          add(details, "p", describe(scope) + (limits ? " · " + limits : ""));
        }
        if (!model.priv[zone].length) add(details, "p", "None");
      }
      for (const ask of model.requests) {
        const row = add(dialog, "fieldset");
        add(row, "legend", describe(ask.scope));
        if (ask.scope.op === "terminal.direct") {
          const banner = add(add(row, "p"), "strong",
            "Warning: Direct Terminal access lets this app interact with chat, forums, notifications, settings, and graph data.");
          banner.setAttribute("role", "alert");
        }
        if (paymentOp(ask.scope.op)) add(row, "p", paymentTerms(ask.scope));
        if (ask.warning) add(add(row, "p"), "strong", ask.warning).setAttribute("role", "alert");
        add(row, "p", "Up to " + ask.maxUses + " uses, until " + new Date(ask.expires).toISOString());
        if (ask.reason || ask.context) {
          const quote = add(row, "blockquote");
          quote.style.cssText = "border-inline-start:3px solid currentColor;padding-inline-start:1em;margin-inline:1em";
          add(quote, "strong", "The app says");
          for (const value of [ask.reason, ask.context]) if (value) add(add(quote, "p"), "bdi", value);
        }
        const choice = add(add(row, "label", "Access "), "select");
        for (const [value, label] of [["deny", "Deny"], ["never", "Do not ask again"],
          ["once", "Allow once"], ["session", "Allow this session"], ["standing", "Keep this grant"]])
          if (value !== "standing" || model.allowStanding !== false) add(choice, "option", label).value = value;
        const uses = add(add(row, "label", " Maximum uses "), "input");
        uses.type = "number";
        uses.min = "1";
        uses.required = true;
        uses.value = uses.max = String(ask.maxUses);
        const seconds = add(add(row, "label", " Shorten to seconds (optional) "), "input");
        seconds.type = "number";
        seconds.min = "1";
        const limits = new Map();
        if (ask.scope.op === "currency.charge") {
          for (const [field, title] of [["per_tx", "Limit per charge"], ["total", "Total charge limit"]]) {
            const input = add(add(row, "label", title + " "), "input");
            input.type = "text";
            input.inputMode = "numeric";
            input.value = ask.scope[field];
            limits.set(field, input);
          }
        }
        rows.push(() => {
          if (choice.value === "deny" || choice.value === "never") return { action: choice.value };
          // A partially typed number can have an empty value and badInput
          // at once. Only a genuinely blank duration inherits the full expiry.
          if (!uses.reportValidity() || !seconds.reportValidity()) return null;
          let caps;
          if (limits.size) {
            caps = Object.fromEntries([...limits].map(([name, input]) => [name, input.value]));
            const field = limits.get("total");
            field.setCustomValidity(narrower(ask.scope, caps) ? "" :
              "Use positive whole amounts within the declared limits. Total must cover one charge.");
            if (!field.reportValidity()) return null;
          }
          return { action: choice.value, ...(caps && { caps }), maxUses: uses.valueAsNumber, expires: seconds.value === ""
            ? ask.expires : Math.min(ask.expires, Date.now() + 1000 * seconds.valueAsNumber) };
        });
      }
      const deny = add(dialog, "button", "Deny all");
      deny.autofocus = true;
      deny.addEventListener("click", event => { if (event.isTrusted) cancel(); });
      add(dialog, "button", "Apply choices").addEventListener("click", event => {
        if (!event.isTrusted) return;
        const answers = rows.map(read => read());
        if (answers.every(Boolean)) finish(answers);
      });
      dialog.addEventListener("cancel", cancel);
      dialog.addEventListener("close", cancel);
      signal.addEventListener("abort", cancel, { once: true });
      surface.inert = true;
      surface.style.opacity = "0.35";
      if (doc.fullscreenElement && typeof doc.exitFullscreen === "function") {
        try { void doc.exitFullscreen(); } catch {}
      }
      doc.body.append(dialog);
      dialog.showModal();
    } catch {
      cancel();
    }
  });
}
