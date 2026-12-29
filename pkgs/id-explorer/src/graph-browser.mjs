// The private reader stays read-only. An authenticated owner host can
// supply the existing fork operations separately for one verified head.
import { verifyRanking } from "./namespace-ranking-reader.mjs";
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

// Adapter for the session's existing private transport. The caller supplies
// authenticated IPC. Nothing here registers an endpoint or selects a key.
export function privateOwnerBridge({ call, query, publish = false, documents = false }) {
  return ({ view, signal }) => {
    const send = (operation, value) => {
      signal.throwIfAborted();
      return call({ view, operation, value }, signal);
    };
    const host = {
      query, resolve: (parent, options) => send("resolve", { parent, options }),
      remember: record => send("remember", record),
      currentChoices: parent => send("currentChoices", parent),
      choices: parent => send("choices", parent),
      replayChoice: (parent, ledger) => send("replayChoice", { parent, ledger }),
    };
    if (publish) {
      host.commit = ({ operation, data, output }) => send("commit", { operation, data,
        output: { ...output, bytes: [...output.bytes] } });
      host.preview = async input => {
        const plan = await send("preview", input);
        if (plan.output) plan.output.bytes = Uint8Array.from(plan.output.bytes);
        return plan;
      };
    }
    if (documents) host.prepareDocument = (target, expected) => send("prepareDocument", { target, expected });
    return host;
  };
}

// Copy only the supported operations. A writer cannot replace the catalog
// reader, expand the visible neighborhood or change the session lifetime.
function ownerActions(host, selected, read, signal) {
  const actions = {};
  async function invoke(method, id, ...args) {
    await read(selected, id);
    signal.throwIfAborted();
    const result = await host[method](...args);
    signal.throwIfAborted();
    if (method !== "commit") await read(selected, id);
    signal.throwIfAborted();
    return result;
  }
  if (host.commit) {
    actions.commit = async input => {
      const { operation } = input, data = structuredClone(input.data);
      const parent = data.parents[0];
      const record = await invoke("commit", parent, input);
      // The response alone cannot make an arbitrary ID navigable. Read a
      // signed parent again so the catalog can disclose its new child.
      const revision = await read(selected, parent);
      signal.throwIfAborted();
      const child = revision.children.find(row => row.id === record?.id);
      const event = child?.signed.event;
      if (!event || event.namespace !== selected.namespace || event.era !== selected.owner.era ||
          event.operation !== operation || event.data.base !== data.base || event.data.target !== data.target ||
          JSON.stringify(event.data.parents) !== JSON.stringify(data.parents) ||
          event.data.nominated !== data.nominated || event.data.classification !== data.classification)
        throw Error("Unverified publication");
      return child;
    };
    if (host.preview) actions.preview = input => invoke("preview", input.base, input);
  }
  if (host.resolve && host.remember && host.currentChoices) {
    actions.query = host.query && Object.freeze(structuredClone(host.query));
    actions.resolve = (parent, options) => invoke("resolve", parent, parent, options);
    actions.remember = record => invoke("remember", record.parent, record);
    actions.currentChoices = parent => invoke("currentChoices", parent, parent);
  }
  if (host.replayChoice) {
    actions.replayChoice = (parent, ledger) => invoke("replayChoice", parent, parent, ledger);
    if (host.choices) actions.choices = parent => invoke("choices", parent, parent);
  }
  if (host.prepareDocument)
    actions.prepareDocument = (target, expected) => invoke("prepareDocument", target, target, expected);
  return actions;
}

export function mountGraphBrowser(root, { signal, owner, weightsOrigin } = {}) {
  if (weightsOrigin !== undefined && (!signal || new URL(weightsOrigin).origin !== weightsOrigin ||
      !weightsOrigin.startsWith("https://"))) throw Error("Ranked search requires a pinned origin and session signal");
  if (owner && !signal) throw Error("Owner actions require a session signal");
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
  const namespace = field("Namespace", weightsOrigin ? "blank for ranked search" : "name or name@home", !weightsOrigin);
  const path = field("Name", "path", true);
  const kind = field("Kind (optional)", "text", false);
  const signature = field("Signature (optional)", "(int,int)", false);
  const submit = el("button", "Open revision");
  submit.type = "submit";
  submit.style.cssText = "background:#08635e;color:white;border:0;padding:.8em 1em;border-radius:.5em;cursor:pointer";
  if (weightsOrigin) {
    const update = () => { submit.textContent = namespace.value ? "Open revision" : "Find ranked matches"; };
    namespace.addEventListener("input", update);
    update();
  }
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

  async function find(query) {
    if (closed) return;
    clear();
    const controller = active = new AbortController(), start = performance.now();
    status.textContent = "Checking matches and published weights…";
    try {
      const decision = await post({ method: "search", query }, controller.signal);
      const { ranked, trace } = await verifyRanking(weightsOrigin, query, decision, { signal: controller.signal });
      if (controller !== active) return;
      const remaining = decision.lifetime - (performance.now() - start);
      if (!Number.isFinite(decision.lifetime) || decision.lifetime > 300000 || remaining <= 0)
        throw Error("Expired");
      timer = setTimeout(() => {
        if (controller !== active) return;
        clear();
        status.textContent = "Search expired. Search again for current results.";
      }, remaining);
      status.textContent = ranked.length ? "Published weights and scores verified." : "No eligible matches.";
      const summary = el("details");
      summary.append(el("summary", "Ranking details"), el("p", "Weights · " + trace.weights),
        el("p", "Policy · " + trace.policy), el("p", "Selection · " + trace.via),
        el("p", trace.mode + " · " + new Date(trace.asOf).toISOString()));
      if (trace.tied) summary.append(el("p", "Equal scores were ordered by home, namespace, binding and target."));
      info.append(summary);
      const list = el("ol");
      for (const row of ranked) {
        const item = el("li"), details = el("details"), button = el("button", "Open exact revision");
        const title = row.contributions.length ? row.score + " points" : "Server selection";
        details.append(el("summary", row.kind + " · " + title), el("p", "Binding · " + row.binding),
          el("p", "Target · " + row.target));
        for (const { signal, weight, value, points } of row.contributions) {
          const measure = value === null ? "unknown" : String(value);
          details.append(el("div", signal + " · " + measure + " × " + weight + " = " + points));
        }
        button.type = "button";
        button.addEventListener("click", () => {
          if (controller === active) void open(row.namespace, query, { binding: row.binding, target: row.target });
        });
        item.append(el("p", row.namespace), details);
        // Reserved server answers have their own authority. An ordinary
        // namespace pin cannot open one through the federation.
        if (row.contributions.length) item.append(button);
        list.append(item);
      }
      result.append(list);
    } catch {
      if (controller !== active) return;
      clear();
      status.textContent = "Search unavailable. Check your access and retry.";
    }
  }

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
      let actions;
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
        if (!pin && selected.owner && owner) {
          const { view, namespace, home, binding, target } = selected;
          const host = await owner(Object.freeze({ view, namespace, home, binding, target,
            era: selected.owner.era, policy: selected.owner.policy,
            query: Object.freeze({ ...query }), signal: controller.signal }));
          controller.signal.throwIfAborted();
          if (host) actions = ownerActions(host, selected, read, controller.signal);
        }
        const browser = mountForkView(result, {
          ...actions,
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
      else if (!saved) status.textContent = actions && Object.keys(actions).length ? "Owner review" : "Read-only view";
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
    if (!namespace.value && weightsOrigin) void find(query);
    else void open(namespace.value, query);
  });
  return Object.freeze({ open, close });
}
