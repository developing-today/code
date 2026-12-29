// Authenticated, read-only Explorer mount for a private same-origin host.
import { mountForkView, revisionComparison } from "./graph-fork-view.mjs";

const el = (tag, text = "") => {
  const node = document.createElement(tag);
  node.textContent = text;
  return node;
};

async function post(input, signal) {
  const response = await fetch("/private/graph-browser", {
    method: "POST", credentials: "same-origin", mode: "same-origin", cache: "no-store",
    redirect: "error", referrerPolicy: "same-origin", signal,
    headers: { "content-type": "application/json" }, body: JSON.stringify(input),
  });
  if (!response.ok || response.headers.get("content-type")?.split(";")[0] !== "application/json")
    throw Error("Revision unavailable");
  return response.json();
}

export function mountGraphBrowser(root, { signal } = {}) {
  signal?.throwIfAborted();
  const section = el("section"), form = el("form"), result = el("div"), info = el("div"), status = el("p");
  section.setAttribute("aria-label", "Find a revision");
  form.style.cssText = "display:flex;align-items:end;gap:.75rem;flex-wrap:wrap";
  function field(name, placeholder, required) {
    const label = el("label", name), control = el("input");
    control.placeholder = placeholder;
    control.maxLength = 1024;
    control.required = required;
    control.autocomplete = "off";
    control.style.cssText = "display:block;margin-top:.35em;padding:.65em;max-width:100%;box-sizing:border-box";
    label.style.cssText = "flex:1 1 9em;min-width:0";
    label.append(control);
    form.append(label);
    return control;
  }
  const namespace = field("Namespace", "name or name@home", true);
  const path = field("Name", "path", true);
  const kind = field("Kind (optional)", "text", false);
  const signature = field("Signature (optional)", "(int,int)", false);
  const submit = el("button", "Open revision");
  submit.type = "submit";
  submit.style.cssText = "background:#08635e;color:white;border:0;padding:.8em 1em;border-radius:.5em;cursor:pointer";
  form.append(submit);
  status.setAttribute("role", "status");
  section.style.overflowWrap = "anywhere";
  section.append(el("h2", "Browse signed revisions"), form, status, info, result);
  root.replaceChildren(section);

  let closed = false, active, timer;
  function clear() {
    clearTimeout(timer);
    active?.abort();
    active = null;
    info.replaceChildren();
    result.replaceChildren();
  }
  function close() {
    closed = true;
    clear();
    section.remove();
    signal?.removeEventListener("abort", close);
  }
  signal?.addEventListener("abort", close, { once: true });

  function open(reference, query, pin = null) {
    // Snapshot the lookup, including a qualified home. A later edit to
    // the form or the caller's query must not redirect these actions.
    const lookup = structuredClone({ reference, query, pin });
    return inspect(lookup.reference, lookup.query, lookup.pin, lookup.pin);
  }

  async function inspect(reference, query, pin, saved, compare = null) {
    if (closed) return false;
    clear();
    const controller = active = new AbortController();
    status.textContent = "Checking the signed binding…";
    function unavailable() {
      if (controller !== active) return;
      clear();
      status.textContent = "Revision unavailable. Check the name and your access, then reopen it.";
    }
    let expires = compare?.expires ?? Infinity;
    function limitLifetime(deadline) {
      controller.signal.throwIfAborted();
      expires = Math.min(expires, deadline);
      const remaining = expires - performance.now();
      if (!(remaining > 0)) throw Error("Expired");
      clearTimeout(timer);
      timer = setTimeout(unavailable, remaining);
    }
    async function resolve(pin, expected) {
      const start = performance.now();
      const selection = await post({ method: "open", reference, query, pin }, controller.signal);
      if (expected && (expected.binding !== selection.binding || expected.target !== selection.target))
        throw Error("Binding changed");
      if (!Number.isFinite(selection.lifetime) || selection.lifetime <= 0 || selection.lifetime > 300000)
        throw Error("Expired");
      limitLifetime(start + selection.lifetime);
      return selection;
    }
    async function read(selection, id) {
      try {
        const data = await post({ method: "read", view: selection.view, id }, controller.signal);
        if (data.object.id !== id) throw Error("Revision changed");
        data.object.bytes = Uint8Array.from(atob(data.object.bytes), c => c.charCodeAt(0));
        return data;
      } catch (error) { unavailable(); throw error; }
    }
    try {
      // Resolve current without a pin so a second rebind fails closed.
      // Read both fresh views only after their bindings have been checked.
      if (compare) limitLifetime(compare.expires);
      const selected = await resolve(pin, compare ?? pin);
      controller.signal.throwIfAborted();
      if (compare) {
        const prior = await resolve(saved, saved);
        if (prior.namespace !== selected.namespace || prior.home !== selected.home ||
          compare.namespace !== selected.namespace || compare.home !== selected.home) throw Error("Scope changed");
        const [left, right] = await Promise.all([read(prior, prior.target), read(selected, selected.target)]);
        controller.signal.throwIfAborted();
        const panel = revisionComparison(left.object, right.object);
        limitLifetime(expires);
        result.replaceChildren(panel);
      } else {
        const browser = mountForkView(result, {
          signal: controller.signal, view: id => read(selected, id), similar: "neighbors",
        });
        if (!await browser.open(selected.target)) throw Error("Unavailable");
      }
      if (controller !== active) return false;
      const details = el("details");
      details.append(el("summary", pin ? "Pinned binding" : "Selected binding"),
        el("p", "Home · " + selected.home), el("p", "Namespace · " + selected.namespace),
        el("p", "Binding · " + selected.binding), el("p", "Target · " + selected.target));
      const action = el("button", pin ? "Open current binding" :
        saved ? "Reopen pinned binding" : "Pin this binding");
      action.type = "button";
      action.style.cssText = "padding:.8em 1em;margin:.5em 0;cursor:pointer";
      action.addEventListener("click", () => {
        if (controller !== active) return;
        const exact = saved ?? { binding: selected.binding, target: selected.target };
        void inspect(reference, query, pin ? null : exact, exact);
      });
      info.replaceChildren(details, action);
      if (pin) status.textContent = "Pinned for this lookup. A new search clears the pin.";
      else if (!saved) status.textContent = "Read-only view";
      else if (saved.binding === selected.binding && saved.target === selected.target)
        status.textContent = "The current binding matches your pin.";
      else {
        status.textContent = saved.target === selected.target ?
          "The binding changed. The target still matches your pin." :
          "The name now points to a different revision. Your pin is unchanged.";
        details.append(el("p", "Pinned binding · " + saved.binding), el("p", "Pinned target · " + saved.target));
        if (saved.target !== selected.target) {
          const button = el("button", compare ? "Open current binding" : "Compare pin with current");
          button.type = "button";
          button.style.cssText = action.style.cssText;
          button.style.marginLeft = ".5em";
          button.addEventListener("click", () => {
            if (controller !== active) return;
            const { binding, target, namespace, home } = selected;
            void inspect(reference, query, null, saved, compare ? null : { binding, target, namespace, home, expires });
          });
          if (compare) status.textContent = "Comparing your pinned revision to the current binding.";
          info.append(button);
        }
      }
      return true;
    } catch { unavailable(); return false; }
  }

  form.addEventListener("submit", event => {
    event.preventDefault();
    const query = { name: path.value };
    if (kind.value) query.kind = kind.value;
    if (signature.value) query.signature = signature.value;
    void open(namespace.value, query);
  });
  return Object.freeze({ open, close });
}
