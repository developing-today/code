// #32435. Install in the trusted top-level harness. The resolver supplies
// the exact immutable change after policy verification. No guest markup,
// callback, selector or window message participates in this decision.
const mounted = new WeakMap();
const labels = Object.freeze({ user: "User override", server: "Server override", app: "App rule", ranked: "Ranked default" });
const keys = ["name", "context", "previous", "target", "rule", "reason"];
const hash = value => typeof value === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(value);
const printable = (value, max) => typeof value === "string" && value.length <= max && value.trim().length &&
  !/[\p{Cc}\p{Cs}\p{Bidi_Control}]/u.test(value);

function valid(change) {
  if (!change || !Object.isFrozen(change) || ![null, Object.prototype].includes(Object.getPrototypeOf(change)) ||
      Reflect.ownKeys(change).length !== keys.length || !keys.every(key => {
        const d = Object.getOwnPropertyDescriptor(change, key);
        return d?.enumerable && Object.hasOwn(d, "value");
      })) return false;
  const { name, context, previous, target, rule, reason } = change;
  return printable(name, 445) && /^[a-z0-9][a-z0-9_.-]{0,63}(?:\/[a-z0-9][a-z0-9_.-]{0,63}){0,7}$/.test(name) &&
    printable(context, 128) && hash(previous) && hash(target) && previous !== target &&
    typeof rule === "string" && Object.hasOwn(labels, rule) && printable(reason, 1024);
}

function add(parent, tag, value, style) {
  const node = parent.ownerDocument.createElement(tag);
  if (value !== undefined) node.textContent = value;
  if (style) node.style.cssText = style;
  parent.append(node);
  return node;
}

function render(doc, change) {
  const dialog = doc.createElement("dialog");
  dialog.setAttribute("aria-label", "Review a changed target");
  dialog.style.cssText = "box-sizing:border-box;inline-size:min(34rem,92vw);max-block-size:90dvh;overflow:auto;" +
    "overflow-wrap:anywhere;font:1rem/1.4 system-ui,sans-serif;border:1px solid GrayText;border-radius:1rem;padding:1.25rem";
  add(dialog, "h2", "Use the new target?", "margin:0;font-size:1.25rem");
  add(dialog, "p", "The app is paused while you review this change.");
  const facts = add(dialog, "dl");
  for (const [label, text, exact] of [["Name", change.name], ["Context", change.context], ["Rule", labels[change.rule]],
    ["Previous target", change.previous, true], ["New target", change.target, true]]) {
    add(facts, "dt", label, "font-weight:600;margin-block-start:0.65rem");
    const value = add(facts, "dd", undefined, "margin:0");
    if (exact) add(value, "code", text, "word-break:break-all;white-space:normal").dir = "ltr";
    else add(value, "bdi", text);
  }
  const region = add(dialog, "blockquote", undefined,
    "margin-inline:0;border-inline-start:3px solid GrayText;padding-inline-start:1rem");
  add(region, "strong", "Reason supplied by the rule");
  const quote = add(region, "div", undefined, "max-block-size:8rem;overflow:auto;white-space:pre-wrap");
  add(quote, "bdi", change.reason);
  const actions = add(dialog, "div", undefined, "display:flex;flex-wrap:wrap;gap:0.75rem;justify-content:end");
  const style = "min-block-size:44px;padding:0.5rem 1rem;border-radius:0.5rem;font:inherit";
  const cancel = add(actions, "button", "Cancel", style);
  const accept = add(actions, "button", "Use new target", style + ";font-weight:600");
  cancel.type = accept.type = "button";
  cancel.autofocus = true;
  return { dialog, cancel, accept };
}

export function overrideDialog(surface, { pause, signal }) {
  const doc = surface.ownerDocument, win = doc.defaultView;
  if (!win || win !== win.top || surface === doc.body || !doc.body?.contains(surface) ||
      !(signal instanceof win.AbortSignal) || typeof pause !== "function") throw Error("trusted-host-required");
  mounted.get(surface)?.();
  let pending = null;
  function retire() {
    if (mounted.get(surface) !== retire) return;
    mounted.delete(surface);
    signal.removeEventListener("abort", retire);
    win.removeEventListener("pagehide", retire);
    pending?.();
  }
  mounted.set(surface, retire);
  signal.addEventListener("abort", retire, { once: true });
  win.addEventListener("pagehide", retire, { once: true });
  if (signal.aborted) retire();
  const active = () => mounted.get(surface) === retire && !signal.aborted && doc.body?.contains(surface);

  return async function confirm(change, withdraw) {
    if (!active() || pending || !valid(change) || doc.querySelector("dialog:modal") ||
        (withdraw !== undefined && (!(withdraw instanceof win.AbortSignal) || withdraw.aborted))) return false;
    const { dialog, cancel, accept } = render(doc, change);
    const inert = surface.inert, opacity = surface.style.opacity, priority = surface.style.getPropertyPriority("opacity");
    const focus = doc.activeElement;
    return new Promise(resolve => {
      let resume;
      const live = () => pending === dismiss && active() && surface.inert && !withdraw?.aborted &&
        dialog.parentNode === doc.body && dialog.matches(":modal") && doc.querySelectorAll("dialog:modal").length === 1;
      const observer = new win.MutationObserver(records => {
        if (!live() || records.some(row => dialog.contains(row.target))) dismiss();
      });
      function finish(approved) {
        if (pending !== dismiss) return;
        pending = null;
        observer.disconnect();
        withdraw?.removeEventListener("abort", dismiss);
        if (dialog.open) dialog.close();
        dialog.remove();
        surface.inert = inert;
        surface.style.setProperty("opacity", opacity, priority);
        if (focus?.isConnected && !doc.querySelector("dialog:modal")) focus.focus({ preventScroll: true });
        try { resume?.(); } catch { approved = false; }
        resolve(Boolean(approved && active() && !withdraw?.aborted));
      }
      function dismiss() { finish(false); }
      pending = dismiss;
      try {
        resume = pause();
        if (pending !== dismiss) {
          resume?.();
          return;
        }
        if (typeof resume !== "function" || !active() || withdraw?.aborted || doc.querySelector("dialog:modal"))
          return dismiss();
        withdraw?.addEventListener("abort", dismiss, { once: true });
        dialog.addEventListener("cancel", dismiss);
        dialog.addEventListener("close", dismiss);
        cancel.addEventListener("click", event => { if (event.isTrusted) dismiss(); });
        accept.addEventListener("click", event => {
          if (event.isTrusted) finish(live() && accept.isConnected && dialog.contains(accept));
        });
        surface.inert = true;
        surface.style.setProperty("opacity", "0.35", "important");
        doc.body.append(dialog);
        dialog.showModal();
        if (!live()) return dismiss();
        observer.observe(doc, { subtree: true, childList: true, attributeFilter: ["open", "inert"] });
        observer.observe(dialog, { subtree: true, characterData: true, attributes: true });
      } catch { dismiss(); }
    });
  };
}
