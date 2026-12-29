// Authenticated private host only. Render the host's recorded decision,
// never uploaded markup. The host authorizes every action independently.
export async function mountReleaseReview(parent, { signal, id, read, act, reviewer = false }) {
  if (!parent.isConnected || signal.aborted) throw Error("review-unavailable");
  const doc = parent.ownerDocument;
  const region = doc.createElement("section");
  region.style.overflowWrap = "anywhere";
  region.setAttribute("aria-label", "Release review");
  parent.append(region);
  const local = new AbortController();
  const lifetime = AbortSignal.any([signal, local.signal]);
  const stop = () => local.abort();
  lifetime.addEventListener("abort", () => {
    region.replaceChildren();
    region.remove();
  }, { once: true });
  doc.defaultView.addEventListener("pagehide", stop, { signal: lifetime, once: true });
  const active = () => !lifetime.aborted && region.isConnected;
  function add(tag, text) {
    const item = doc.createElement(tag);
    item.textContent = text;
    region.append(item);
    return item;
  }
  let busy = false;
  async function render() {
    const row = await read(id, lifetime);
    if (!active() || row?.id !== id) throw Error("review-unavailable");
    const { record, reason, state } = row;
    region.replaceChildren();
    add("h2", record.listing.title + " · " + record.listing.version);
    const status = add("p", state.replaceAll("-", " ") + " — " + reason);
    status.setAttribute("role", "status");
    add("p", "Publisher " + record.publisher);
    if (record.group) add("p", "Group " + record.group.owner + " · Submitted by " + record.actor);
    add("p", "Release " + record.manifest);
    add("p", "Review " + id);
    add("p", "Build " + record.buildSha256 + " · " + record.route);
    add("p", "Admission evidence " + record.evidence);
    add("p", "Services " + (record.services.join(", ") || "None"));
    add("p", "Effects " + JSON.stringify(record.priv));
    add("p", "Libraries " + JSON.stringify(record.libraries));
    for (const item of row.history) add("p", item.state.replaceAll("-", " ") + " · " + item.reason);
    function button(label, op, field) {
      const element = add("button", label);
      element.type = "button";
      element.addEventListener("click", async event => {
        if (!event.isTrusted || !active() || busy || !element.isConnected) return;
        const note = field?.value.trim();
        if (field && !note) {
          status.textContent = "Explain your decision first.";
          return;
        }
        busy = true;
        element.disabled = true;
        status.textContent = "Checking release…";
        try {
          await act(id, op, note, lifetime);
          await render();
        } catch {
          if (active()) {
            region.replaceChildren();
            add("p", "Release review unavailable. Reopen the queue to check its current status.");
          }
        } finally { busy = false; }
      }, { signal: lifetime });
    }
    if (!reviewer) {
      if (state === "draft") button("Submit for checks", "submit");
      if (state === "approved") button("Publish package", "publish");
    } else if (["review-required", "approved", "published"].includes(state)) {
      const why = add("textarea", "");
      why.maxLength = 240;
      why.setAttribute("aria-label", "Decision reason");
      if (state === "review-required") {
        button("Approve", "approved", why);
        button("Reject", "rejected", why);
      } else button("Revoke", "revoked", why);
    }
  }
  try {
    await render();
    return stop;
  } catch {
    stop();
    throw Error("review-unavailable");
  }
}
