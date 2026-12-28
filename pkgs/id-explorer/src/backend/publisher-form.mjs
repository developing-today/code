// Only mount inside the authenticated host. No URL, storage, network,
// execution authority or uploader is chosen by a publisher or guest.
const element = (tag, value) => {
  const node = document.createElement(tag);
  if (value !== undefined) node.textContent = value;
  return node;
};
function field(parent, title, kind = "text") {
  const label = element("label", title);
  const input = element(kind === "long" ? "textarea" : Array.isArray(kind) ? "select" : "input");
  if (Array.isArray(kind)) for (const [value, name] of kind) input.add(new Option(name, value));
  else if (kind === "long") input.maxLength = 2048;
  else input.type = kind;
  input.autocomplete = "off";
  label.append(input);
  parent.append(label);
  return input;
}
function panel(root, host, signal, heading) {
  signal.throwIfAborted();
  if (window !== window.top) throw Error("Top-level account required");
  const actor = host.account();
  if (!actor) throw Error("Account required");
  const shell = element("section"), status = element("p"), content = element("div");
  shell.className = "backend-admission";
  status.setAttribute("role", "status");
  shell.append(element("h1", heading), content, status);
  root.replaceChildren(shell);
  signal.addEventListener("abort", () => shell.remove(), { once: true });
  function current() {
    signal.throwIfAborted();
    if (actor !== host.account() || !root.contains(shell)) {
      shell.remove();
      throw Error("Account changed");
    }
  }
  async function call(op, ...args) {
    current();
    const value = await host.call(op, args, signal);
    current();
    if (!value || value.refused) throw Error("Refused");
    return value;
  }
  async function run(action) {
    if (content.inert || signal.aborted) return;
    content.inert = true;
    status.textContent = "Working…";
    try {
      current();
      const message = await action();
      current();
      status.textContent = message ?? "";
    } catch {
      content.replaceChildren();
      status.textContent = "Unable to confirm this request. Reopen it to check your access and the latest decision.";
    } finally { content.inert = false; }
  }
  function button(title, action) {
    const control = element("button", title);
    control.type = "button";
    control.addEventListener("click", event => {
      if (event.isTrusted && content.contains(control)) void run(action);
    });
    return control;
  }
  return { content, call, run, button };
}
const line = (title, text) => {
  const p = element("p");
  p.append(element("strong", title + " "), element("bdi", text));
  return p;
};
function privileges(area, { effects, pins, callers, interval, protocol }) {
  if (protocol) area.append(line("Command protocol", protocol.name), line("Allowed commands", protocol.commands.join(", ")),
    element("p", "Joined clients share one model and can read its view. Only commands advance the model."));
  area.append(element("h2", "Server access"), line("Requested access", effects.join(", ") || "None"));
  if (interval !== null) area.append(line("Unattended interval", interval + " ms"));
  for (const row of pins) area.append(line("Dependency " + row.id, row.sha256));
  for (const id of callers) area.append(line("Allowed backend", id));
}

export function mountBackendSubmission(root, { host, project, signal }) {
  const { content, call, run, button } = panel(root, host, signal, "Submit a shared backend");
  const { backend, route, artifact, clients, callers, stepMs, maxSteps, idle, intervalMs, protocol } = structuredClone(project);
  const scope = { backend, route, abi: "id.backend/v1", artifact, clients, callers, stepMs, maxSteps, idle, intervalMs,
    ...(protocol !== undefined && { protocol }) };
  return run(async () => {
    const disclosure = await call("describe", scope);
    content.append(line("Backend", backend), line("Server ABI", scope.abi), line("Artifact", artifact),
      line("Idle behavior", idle === "pure" ? "Bounded catch-up" : "Freeze while empty"),
      line("Maximum steps", maxSteps), line("Step duration", stepMs + " ms"));
    for (const client of clients) content.append(line("Client", client));
    privileges(content, disclosure);
    let justification, confirm;
    if (disclosure.effects.length) {
      justification = field(content, "Why is this access needed?", "long");
      confirm = field(content, "I reviewed the requested access", "checkbox");
    }
    content.append(element("h2", "Source and rights"));
    const source = field(content, "Source reference");
    source.value = project.source ?? "";
    const whyWasm = route === "wasm" ? field(content, "Why submit Wasm directly?", "long") : null;
    const license = field(content, route === "wasm" ? "Wasm license" : "Build license");
    const sourceLicense = field(content, "Source license");
    const rights = field(content, "Rights to publish", [
      ["", "Choose one"], ["owned", "I own the material"], ["licensed", "I have permission"],
      ["doubtful", "Ownership needs review"],
    ]);
    const extra = element("div");
    const whyLicense = field(extra, "Why should this license be allowed?", "long");
    const whySafe = field(extra, "Why is distribution safe?", "long");
    const affirmation = field(extra, "I affirm that I have the rights to submit this work", "checkbox");
    function assess() {
      extra.hidden = rights.value !== "doubtful" && [license, sourceLicense].every(input =>
        !input.value.trim() || host.approvedLicense(input.value.trim()) === true);
    }
    for (const input of [rights, license, sourceLicense]) input.addEventListener("input", assess);
    assess();
    content.append(extra, element("h2", "Private evidence"),
      element("p", "Attach up to 16 supporting files, each up to 512 KiB. Only reviewers can inspect the submitted evidence."));
    const files = field(content, "Supporting files", "file");
    files.multiple = true;
    content.append(button("Submit for admission", async () => {
      assess();
      const required = [source, license, sourceLicense, rights, whyWasm, justification,
        ...(!extra.hidden ? [whyLicense, whySafe] : [])].filter(Boolean);
      const missing = required.find(input => !input.value.trim());
      if (missing || (confirm && !confirm.checked) || (!extra.hidden && !affirmation.checked))
        return "Complete the required fields and confirmations.";
      if (!/^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(source.value.trim()))
        return "Use the exact graph reference for the source.";
      const selected = [...files.files];
      if (selected.length > 16 || selected.some(file => !file.size || file.size > 512 * 1024))
        return "Choose up to 16 nonempty files of 512 KiB or less.";
      const request = { ...scope, source: source.value.trim(), license: license.value.trim(),
        sourceLicense: sourceLicense.value.trim(), ownership: rights.value,
        ...(whyWasm && { whyWasm: whyWasm.value.trim() }),
        ...(confirm && { acknowledged: disclosure.id, justification: justification.value.trim() }),
        ...(!extra.hidden && { whyLicense: whyLicense.value.trim(), whySafe: whySafe.value.trim(), affirmation: true }) };
      const proof = new Set();
      for (const file of selected) proof.add(await call("upload", new Uint8Array(await file.arrayBuffer())));
      const result = await call("submit", { ...request, proof: [...proof] });
      content.replaceChildren(line("Request", result.version),
        element("p", "Server execution requires a separate metered preparation and installation."));
      return result.status === "pending" ? "Submitted for independent review." :
        result.status === "accepted" ? "Admission accepted." : "Request rejected.";
    }));
  });
}

export function mountBackendDecision(root, { host, version, signal }) {
  const { content, call, run, button } = panel(root, host, signal, "Review a shared backend");
  return run(async () => {
    const { status, manifest: m, form } = await call("review", version);
    content.append(line("Request", version), line("Publisher", m.publisher), line("Backend", m.backend),
      line("Artifact", m.artifact), line("Server ABI", m.abi), line("Route", m.origin.route),
      line("Idle behavior", m.idle), line("Maximum steps", m.maxSteps), line("Step duration", m.stepMs + " ms"));
    for (const id of m.clients) content.append(line("Client", id));
    for (const [metric, amount] of Object.entries(m.budget)) content.append(line(metric, amount));
    privileges(content, { effects: m.effects, pins: m.origin.libraries, callers: m.callers,
      interval: m.schedule?.intervalMs ?? null, protocol: m.protocol });
    content.append(element("h2", "Source and rights"));
    for (const [key, label] of Object.entries({ source: "Source", sourceLicense: "Source license",
      license: "Build license", ownership: "Rights", whyWasm: "Direct Wasm", whyLicense: "License rationale",
      whySafe: "Distribution safety", affirmation: "Rights affirmed", justification: "Access rationale" }))
      if (Object.hasOwn(form, key)) content.append(line(label, form[key]));
    for (const id of form.proof) {
      const row = line("Private evidence", id);
      row.append(button("Inspect evidence", async () => {
        await call("inspect", version, id);
        return "Evidence opened in the private viewer.";
      }));
      content.append(row);
    }
    if (status !== "pending") return "Request " + status + ".";
    const decision = field(content, "Decision", [["", "Choose a decision"], ["accepted", "Accept"], ["rejected", "Reject"]]);
    const reason = field(content, "Review reason", "long");
    content.append(button("Record decision", async () => {
      if (!decision.value || !reason.value.trim()) return "Choose a decision and give a reason.";
      const result = await call("review", version, decision.value, reason.value.trim());
      content.replaceChildren(line("Request", version));
      return "Request " + result.status + ".";
    }));
  });
}

// The player host is bound to one authenticated client and world. Neither
// the guest nor a URL supplies the effects, version, caller or destination.
export function mountBackendJoin(root, { host, signal }) {
  const { content, call, run, button } = panel(root, host, signal, "Join a shared world");
  const descriptions = {
    clock: "The server uses simulated time supplied by the host.",
    dependency: "The server uses libraries pinned to approved versions.",
    "backend-call": "Other approved backends can send commands to this world.",
    interval: "The server can run on a schedule while nobody is connected.",
  };

  async function review(changed) {
    content.replaceChildren();
    const { backend, version, effects, intervalMs } = await call("reviewJoin");
    if (typeof backend !== "string" || !/^[a-z][a-z0-9_-]{0,47}$/.test(backend) ||
        typeof version !== "string" || !/^[a-f0-9]{64}$/.test(version) ||
        !Array.isArray(effects) || effects.length > 32 ||
        !effects.every(effect => typeof effect === "string" && Object.hasOwn(descriptions, effect)) ||
        (intervalMs !== null && (!Number.isSafeInteger(intervalMs) || intervalMs < 1000 || intervalMs > 86400000)) ||
        effects.includes("interval") !== (intervalMs !== null)) throw Error("Invalid server disclosure");
    content.append(line("Backend", backend), line("Version", version), element("h2", "Server access"));
    if (!effects.length) content.append(element("p", "This version requests no privileged access."));
    for (const effect of effects) content.append(element("p", descriptions[effect]));
    if (intervalMs !== null) content.append(line("Scheduled interval", intervalMs + " ms"));

    const confirm = effects.length ? field(content, "I reviewed this version’s server access", "checkbox") : null;
    const decline = button("Decline", () => {
      content.replaceChildren();
      return "You did not join this world.";
    });
    const join = button("Join this version", async () => {
      if (confirm && !confirm.checked) return "Confirm you reviewed the server access first.";
      const result = await call("join", version);
      if (result.status === "disclose") return review(true);
      if (result.status === "catch-up") {
        join.textContent = "Continue joining";
        return "The world is catching up. Continue to process the next batch.";
      }
      if (result.status === "capacity" || result.status === "backpressure") {
        join.textContent = "Retry joining";
        return "The server is busy. Try again later.";
      }
      if (result.status !== "join") throw Error("Join refused");
      content.replaceChildren(line("Backend", backend), line("Version", version));
      return "You joined this world.";
    });
    content.append(join, decline);
    return changed ? "The server version changed. Review its access before joining." :
      "Review this version before joining.";
  }
  return run(() => review(false));
}
