// Private, host-owned controls for an admitted text-command release.
// The named connection rechecks the signed build at every action. The
// guest supplies text and a snapshot, never HTML, handlers or a transport.
// Use the exact startup actions under the current guest's normal budget.
// The storage envelope can fit snapshots the guest cannot restore.
export async function saveReopenableProgress(release, progress, snapshot, current, signal) {
  const actions = [{ op:"restore", text:snapshot }, { op:"view" }, { op:"snapshot" }];
  const check = await release.run({ actions });
  if (signal.aborted || !current() || !check.ok ||
      typeof check.results[0] !== "string" || check.results[1] !== snapshot) return false;
  await progress.save(snapshot, signal);
  return true;
}

export function appendReleasePlayer(parent, release, { observe, trackFrames, progress }, current, signal) {
  const doc = parent.ownerDocument;
  const region = doc.createElement("section");
  region.setAttribute("aria-label", "Isolated app");
  const make = (tag, text) => {
    const el = doc.createElement(tag);
    if (text) el.textContent = text;
    region.append(el);
    return el;
  };
  make("h3", "Run this build");
  make("p", progress ?
    "Start resumes your local save. Commands update this device. Private backup follows your sync setting." :
    "Commands run in isolation. This session keeps one local snapshot until you leave. Restart clears it.");
  const button = label => {
    const control = make("button", label);
    control.type = "button";
    control.style.minHeight = "44px";
    return control;
  };
  const start = button("Start app");
  const output = make("pre");
  output.setAttribute("aria-label", "App view");
  output.style.whiteSpace = "pre-wrap";
  output.style.overflowWrap = "anywhere";
  const input = make("input");
  input.type = "text";
  input.setAttribute("aria-label", "App command");
  input.autocomplete = "off";
  input.maxLength = 4096;
  input.style.minHeight = "44px";
  const send = button("Send command"), touch = button("Send touch");
  const state = make("p");
  state.setAttribute("role", "status");
  const leave = button("End session");
  parent.append(region);
  let snapshot, busy = false;
  function enable(enabled) {
    input.disabled = send.disabled = touch.disabled = !enabled;
  }
  enable(false);
  function clear() {
    snapshot = undefined;
    output.textContent = input.value = state.textContent = "";
    enable(false);
    start.disabled = leave.disabled = true;
    region.replaceChildren();
  }
  signal.addEventListener("abort", clear, { once: true });
  leave.addEventListener("click", event => {
    if (event.isTrusted && leave.isConnected && current()) release.disconnect();
  }, { signal });
  async function act(event, op) {
    if (!event.isTrusted || busy || signal.aborted || !region.isConnected || !current()) return;
    if (op && (snapshot === undefined || input.disabled)) return;
    event.preventDefault();
    const startTime = performance.now();
    const actions = [];
    const resume = progress && !op && snapshot===undefined;
    if (op) actions.push({ op: "restore", text: snapshot }, { op, participant: 1, text: input.value });
    else {
      snapshot = undefined;
      input.value = output.textContent = "";
    }
    actions.push({ op: "view" }, { op: "snapshot" });
    busy = start.disabled = true;
    enable(false);
    state.textContent = "Running…";
    let result, firstInteractive, finishFrames;
    // Exclude the start and restart prompts. Only measure already
    // admitted commands. Never give the observer access to their text.
    if (op) {
      try { finishFrames = trackFrames?.(); } catch { /* optional measurement */ }
    }
    try {
      const saved = resume ? await progress.read() : null;
      if (signal.aborted || !current()) return;
      if (saved) actions.unshift({ op:"restore",text:saved });
      result = await release.run({ actions });
      if (signal.aborted || !region.isConnected || !current()) return;
      if (!result.ok) {
        state.textContent = "The host stopped this run.";
        return;
      }
      const [view, next] = result.results;
      if (typeof view !== "string" || typeof next !== "string" || !next.length)
        throw Error("unsupported view");
      if (saved && saved!==next) throw Error("Could not restore this copy");
      if (op && progress) {
        let savedEdit;
        try { savedEdit = await saveReopenableProgress(release, progress, next, current, signal); }
        catch {
          if (!signal.aborted && current())
            state.textContent = "Could not save this edit. Check storage and other tabs, then retry.";
          return;
        }
        if (signal.aborted || !current()) return;
        if (!savedEdit) {
          state.textContent = "This edit could not reopen. Your previous state is unchanged. Try a smaller edit.";
          return;
        }
      }
      output.textContent = view;
      snapshot = next;
      input.value = "";
      state.textContent = "Ready";
      start.textContent = "Restart app";
      enable(true);
      if (!op) firstInteractive = performance.now();
    } catch {
      if (!signal.aborted && current()) state.textContent = "Run unavailable";
    } finally {
      try { finishFrames?.(); } catch { /* optional measurement */ }
      busy = false;
      if (!signal.aborted && current()) {
        start.disabled = false;
        enable(snapshot !== undefined);
        if (result?.metering && observe) {
          // This measures a warm launch from the verified release already
          // in the host. Do not infer transport cost or guest paint time.
          try {
            const metrics = firstInteractive === undefined ? {} : { startup: { start: startTime, firstInteractive } };
            Promise.resolve(observe(structuredClone(result.metering), metrics)).catch(() => {});
          } catch { /* measurement is independent of admission */ }
        }
      }
    }
  }
  start.addEventListener("click", event => act(event), { signal });
  send.addEventListener("click", event => act(event, "input"), { signal });
  touch.addEventListener("click", event => act(event, "touch"), { signal });
  input.addEventListener("keydown", event => {
    if (event.key === "Enter" && !event.isComposing) act(event, "input");
  }, { signal });
}
