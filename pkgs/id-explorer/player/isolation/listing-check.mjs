// Internal host listing only. Use a dedicated host-owned region, never a
// guest document. Any newer check owns the region immediately.
const bound = new WeakMap();

export async function showDemoCheck(region, connection, input, id, bytes) {
  const doc = region.ownerDocument;
  if (!region.isConnected || doc.defaultView !== doc.defaultView.top || region === doc.body)
    throw Error("trusted-host-required");
  bound.get(region)?.();
  let timer, lease;
  const active = () => bound.get(region) === clear && region.isConnected;
  function clear() {
    clearTimeout(timer);
    lease?.removeEventListener("abort", clear);
    if (bound.get(region) !== clear) return;
    bound.delete(region);
    region.replaceChildren();
  }
  bound.set(region, clear);
  region.setAttribute("role", "status");
  region.textContent = "Checking this build…";
  try {
    const { summary, expires, signal } = await connection.checkDemo(input, id, bytes);
    if (!active()) { clear(); return clear; }
    lease = signal;
    const remaining = expires - Date.now();
    if (signal.aborted || remaining <= 0) { clear(); return clear; }
    const heading = doc.createElement("strong");
    heading.textContent = "Verified demo";
    const build = doc.createElement("code");
    build.textContent = summary.buildSha256;
    const list = doc.createElement("ul");
    const row = text => {
      const entry = doc.createElement("li");
      entry.textContent = text;
      list.append(entry);
    };
    row("Started in isolation");
    row("Restored the saved state");
    row("Replayed " + summary.steps + (summary.steps === 1 ? " input" : " inputs") + " offline");
    if (summary.touchCommands) {
      row(summary.touchCommands + (summary.touchCommands === 1 ? " touch command" : " touch commands") +
        " in replay");
    }
    signal.addEventListener("abort", clear, { once: true });
    timer = setTimeout(clear, Math.min(remaining, 2_147_483_647));
    region.replaceChildren(heading, list, build);
  } catch {
    // Guest exceptions, app text and private decision reasons never render.
    if (active()) region.textContent = "Demo verification unavailable";
  }
  return clear;
}
