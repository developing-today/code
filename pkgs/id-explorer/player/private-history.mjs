// Only the owner's private catalog can offer an archived run.
// Uploaded files and peer selections do not supply executable code.
export function mountOwnerHistory(root, { item, current, render, download, active }) {
  const doc = root.ownerDocument;
  const node = (tag, text, className) => {
    const el = doc.createElement(tag);
    if (text) el.textContent = text;
    if (className) el.className = className;
    return el;
  };
  const button = (label, click) => {
    const el = node("button", label);
    el.type = "button";
    el.onclick = click;
    return el;
  };
  const field = node("fieldset", "", "replay-history");
  const choice = node("div", "", "replay-row");
  const status = node("p", "", "replay-status");
  status.setAttribute("role", "status");
  const stage = node("div", "", "history-surface");
  const actions = node("div", "", "replay-row");
  const sources = node("ol", "", "history-sources");
  const input = node("input");
  input.placeholder = "Command for this version";
  input.setAttribute("aria-label", "Private run input");
  input.maxLength = 2000;
  input.autocomplete = "off";
  const info = node("p", "", "replay-status");
  const verify = button("Verify archived run", () => send("exact"));
  const start = button("Play this version", () => send("start"));
  const submit = button("Send input", () => send("input", { text: input.value }));
  const end = button("Finish private run", () => send("end"));
  const cancel = button("Discard", () => send("cancel"));
  input.onkeydown = event => {
    if (event.key === "Enter" && !event.isComposing) {
      event.preventDefault();
      submit.click();
    }
  };
  for (const type of ["keydown", "keyup", "keypress"]) field.addEventListener(type, e => e.stopPropagation());
  choice.append(verify, start);
  field.append(node("legend", "Archived version · " + item.appVersion),
    node("p", "Verification uses the original answers. A new private run can use compatible or current data. It has no rank or automatic upload.", "replay-status"),
    choice, status, stage, actions, info, sources);
  root.replaceChildren(field);
  root.hidden = false;
  let play = null, busy = false, closed = false, timer;
  const valid = () => !closed && current() && root.contains(field);
  const command = (body, keepalive = false) => fetch("/try/runs/" + item.runId + "/history", {
    method: "POST", credentials: "same-origin", mode: "same-origin", redirect: "error", cache: "no-store",
    headers: { "content-type": "application/json", "x-id-viewer": item.owner },
    signal: AbortSignal.timeout(20000), body: JSON.stringify(body), keepalive,
  });
  function forget() {
    clearTimeout(timer);
    input.value = "";
    actions.replaceChildren();
    sources.replaceChildren();
    info.textContent = "";
    stage.replaceChildren();
    choice.hidden = false;
    if (play) active(false);
    play = null;
  }
  function discard(seat) {
    if (seat && current()) void command({ action: "cancel", ...seat }, true).catch(() => {});
  }
  function close() {
    if (closed) return;
    closed = true;
    if (!busy) discard(play);
    forget();
    field.remove();
    if (!root.childElementCount) root.hidden = true;
  }
  function evidence(data) {
    const rows = data.decisions.map(d => {
      const label = { recorded: "Recorded answer", compatible: "Compatible substitute", current: "Current answer" }[d.source];
      const reason = { unavailable: "original unavailable", not_found: "original missing",
        "new-request": "new request" }[d.reason] ?? d.reason;
      return node("li", [label, d.reader, reason, d.compatible === "unavailable" && "substitute unavailable"]
        .filter(Boolean).join(" · "));
    });
    info.textContent = rows.length ? "Graph answers in this new run" : "";
    sources.replaceChildren(...rows);
  }
  async function send(action, fields = {}) {
    if (!valid()) return close();
    if (busy) return;
    busy = true;
    field.disabled = true;
    status.textContent = "Checking the archive…";
    if (!play) forget();
    try {
      const res = await command({ action, ...(play ?? { generation: item.historyGeneration }), ...fields });
      const data = await res.json();
      if (data.publishable !== false) throw Error();
      const seat = data.status === "playing" ? { playId: data.playId, step: data.next } : null;
      if (!valid()) {
        discard(seat);
        return close();
      }
      if (data.status === "inspection-only" || data.status === "incomplete") {
        forget();
        status.textContent = data.reason === "retracted" ? "Retracted · inspection only" :
          data.reason === "quarantined" ? "Quarantined · inspection only" :
          data.reason === "busy" ? "Another private run is open. Finish it first." :
          data.reason === "source-changed" ? "The saved run changed. Refresh runs before opening it." :
          "The archived release or its evidence is unavailable. Refresh runs to try again.";
        return;
      }
      if (!res.ok) throw Error();
      if (data.status === "exact" && action === "exact") {
        status.textContent = data.retracted ? "Exact replay · retracted · private only" :
          "Exact replay verified with the original build and recorded answers.";
      } else if (data.status === "cancelled") {
        forget();
        status.textContent = "Private session discarded.";
      } else if (data.status === "ended" && data.playId === play?.playId) {
        forget();
        evidence(data);
        status.textContent = "Private run finished. Save a copy before leaving." + (data.retracted ? " Retracted." : "");
        actions.append(button("Save private replay", () => {
          if (!valid()) return close();
          download("private-replay.idrun.json", data.transcript);
        }));
      } else if (seat && Number.isSafeInteger(seat.step) && seat.step === (play ? play.step + 1 : 1) &&
          (play ? play.playId === seat.playId : action === "start")) {
        if (!play) {
          active(true);
          timer = setTimeout(() => {
            if (busy) return close();
            discard(play);
            forget();
            status.textContent = "The private session expired. Start again to keep playing.";
          }, 300_000);
        }
        play = seat;
        choice.hidden = true;
        status.textContent = "New private run · unranked" + (data.retracted ? " · retracted content" : "");
        const onInput = text => { if (seat === play) void send("input", { text: String(text) }); };
        render(stage, data.viewText, { onInput, onAction: onInput, onNavigate() {} });
        input.value = "";
        actions.replaceChildren(input, submit);
        for (const interval of data.intervals) {
          actions.append(button("Step " + interval + " ms", () => send("tick", { interval })));
        }
        actions.append(end, cancel);
        evidence(data);
      } else throw Error();
    } catch {
      discard(play);
      forget();
      status.textContent = "Could not confirm this session. Refresh runs before trying again.";
    } finally {
      busy = false;
      field.disabled = false;
    }
  }
  return close;
}
