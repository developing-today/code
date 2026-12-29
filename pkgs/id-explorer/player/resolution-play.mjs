// A trusted, top-level player surface. The private host retains its run
// archive, authentication and keys. The guest never mounts into this DOM.
export function mountResolutionPlay(region, { signal, allowed, play, replay, score, history = [] }) {
  const doc = region.ownerDocument;
  if (doc.defaultView !== doc.defaultView.top || signal.aborted || allowed() !== true)
    throw Error("Private player unavailable");
  const make = (tag, value) => {
    const node = doc.createElement(tag);
    if (value !== undefined) node.textContent = value;
    return node;
  };
  const button = label => {
    const node = make("button", label);
    node.type = "button";
    return node;
  };
  const section = make("section"), status = make("p"), details = make("dl");
  const fresh = button("Start new play"), exact = button("Replay recorded run"), check = button("Check private score");
  const runs = make("select");
  status.setAttribute("role", "status");
  runs.setAttribute("aria-label", "Saved run");
  runs.style.maxInlineSize = "100%";
  section.style.overflowWrap = "anywhere";
  section.append(make("h2", "Private play"), fresh, make("h3", "Saved runs"), runs, exact);
  if (score) section.append(check);
  section.append(status, details);
  region.append(section);
  let busy = false, decline;
  function close() {
    decline?.();
    section.remove();
  }
  signal.addEventListener("abort", close, { once: true });
  const active = () => !signal.aborted && section.isConnected && allowed() === true;
  function setBusy(pending) {
    busy = pending;
    fresh.disabled = pending;
    runs.disabled = exact.disabled = check.disabled = pending || runs.length === 0;
    section.setAttribute("aria-busy", String(pending));
  }
  function save({ runId, altered }) {
    const option = make("option", (altered ? "Altered" : "Recorded") + " · " + runId);
    option.value = runId;
    runs.prepend(option);
    runs.value = runId;
  }
  for (const row of history) save(row);
  setBusy(false);
  function row(list, name, value) {
    list.append(make("dt", name), make("dd", value));
  }
  function confirm(change) {
    if (!active() || decline || !busy) return false;
    return new Promise(resolve => {
      const dialog = make("dialog"), facts = make("dl");
      dialog.setAttribute("aria-label", "Review changed dependency");
      dialog.style.boxSizing = "border-box";
      dialog.style.maxInlineSize = "min(38rem, 94vw)";
      dialog.style.overflowWrap = "anywhere";
      const cancel = button("Cancel"), accept = button("Use changed target");
      cancel.autofocus = true;
      row(facts, "Name", change.name);
      row(facts, "Previous target", change.previous);
      row(facts, "Proposed target", change.target);
      row(facts, "Selected by", change.rule);
      row(facts, "Reason", change.reason);
      dialog.append(make("h2", "This dependency changed"), facts,
        make("p", "Starting a new run keeps your previous recording unchanged."), cancel, accept);
      let settled = false;
      const finish = ok => {
        if (settled) return;
        settled = true;
        decline = undefined;
        dialog.close();
        dialog.remove();
        resolve(ok);
      };
      decline = () => finish(false);
      cancel.addEventListener("click", decline);
      dialog.addEventListener("cancel", decline);
      dialog.addEventListener("close", decline);
      accept.addEventListener("click", event => {
        if (event.isTrusted) finish(dialog.open && active());
      });
      section.append(dialog);
      dialog.showModal();
      cancel.focus();
    });
  }

  async function perform(action) {
    if (!active()) return close();
    if (busy) return;
    setBusy(true);
    details.replaceChildren();
    status.textContent = "Checking local permissions…";
    try {
      if (action === check) {
        const { verified, retracted, points } = await score(runs.value);
        if (!active()) return close();
        status.textContent = retracted ? "Retracted. Score ineligible." :
          verified === true ? "Private score verified. " + points + " points." : "Score ineligible.";
        return;
      }
      const starting = action === fresh;
      const view = starting ? await play(confirm) : await replay(runs.value);
      if (!active()) return close();
      if (!view && starting) {
        status.textContent = "Change declined. Previous run unchanged.";
        return;
      }
      if (starting) save(view);
      const outcome = starting ? (view.altered ? "Altered run saved." : "Run saved.") :
        view.replayed ? "Replayed exact locally held data." :
          view.missing ? "Inspect only. Data missing on this device." : "Inspect only. Local execution unavailable.";
      status.textContent = (view.retracted ? "Retracted. Score ineligible. " : "") + outcome;
      row(details, "Recorded target", view.target);
      row(details, "Selected by", view.originalRule ?? view.rule);
      row(details, "Resolution ledger", view.ledger);
    } catch {
      if (active()) status.textContent = "Run unavailable. Check access and recorded data.";
    } finally {
      decline?.();
      if (active()) setBusy(false);
      else close();
    }
  }
  for (const action of [fresh, exact, check]) action.addEventListener("click", event => {
    if (event.isTrusted) void perform(action);
  });
  runs.addEventListener("change", () => {
    details.replaceChildren();
    status.textContent = "";
  });
  return { close };
}

// A trusted private input loop for the graph-enabled Trio Drop adapter.
// The release draws its normal text view. Only host-selected game keys
// reach the recorder. The verifier determines the score independently.
export async function drivePrivateTrio(region, { signal, allowed, view, input }) {
  const doc = region.ownerDocument;
  const active = () => !signal.aborted && region.isConnected && allowed() === true;
  if (doc.defaultView !== doc.defaultView.top || !active()) throw Error("Private play unavailable");
  const board = doc.createElement("pre"), keys = doc.createElement("div");
  board.setAttribute("aria-label", "Trio Drop");
  board.style.whiteSpace = "pre-wrap";
  board.style.overflowWrap = "anywhere";
  const controls = [["Left", "a"], ["Right", "d"], ["Turn", "w"], ["Down", "s"], ["Drop", "x"]];
  const buttons = controls.map(([label]) => {
    const button = doc.createElement("button");
    button.type = "button";
    button.textContent = label;
    button.disabled = true;
    keys.append(button);
    return button;
  });
  region.append(board, keys);
  try {
    while (active()) {
      const screen = await view();
      if (!active() || typeof screen !== "string" || screen.length > 8192) break;
      board.textContent = screen;
      if (screen.includes("GAME OVER") || screen.includes("YOU WIN")) return;
      if (!screen.includes("[Drop]")) break;
      const key = await new Promise(resolve => {
        const turn = new AbortController();
        const stop = value => { turn.abort(); resolve(value); };
        signal.addEventListener("abort", () => stop(null), { signal: turn.signal });
        buttons.forEach((button, i) => {
          button.disabled = !screen.includes("[" + controls[i][0] + "]");
          button.addEventListener("click", event => {
            if (event.isTrusted && !button.disabled) stop(controls[i][1]);
          }, { signal: turn.signal });
        });
      });
      for (const button of buttons) button.disabled = true;
      if (!key || !active()) break;
      await input(key);
    }
    throw Error("Private play interrupted");
  } finally {
    board.remove();
    keys.remove();
  }
}
