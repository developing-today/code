// Private author surface. Never imported by the public Store or fed a
// listing. The host supplies its own admission key and authenticated
// preview adapter. The guest receives only text commands and local state.
import { digest } from "../src/run-evidence.mjs";
import { appendReleasePlayer } from "../player/isolation/release-player.mjs";
import { admit, defaultBudget, runIsolated } from "../player/isolation/sandbox.mjs";

function check(ok) {
  if (!ok) throw Error("preview-unavailable");
}

export function mountAuthorPreview(parent, options) {
  return mountDraft(parent, options);
}

async function mountDraft(parent, {
  signal, reader, authority, pins, budget, observe, preview,
}, group) {
  const { app, author, build, expires, read, current } = preview;
  const publisher = group ? group.publisher : author;
  check(!signal.aborted && parent.isConnected && reader === (group ? group.viewer : author) &&
    /^u-[0-9a-f]{64}$/.test(reader) &&
    Number.isSafeInteger(expires) && expires > Date.now() && expires <= Date.now() + 60_000);
  const session = new AbortController();
  const lifetime = AbortSignal.any([signal, session.signal]);
  const stop = () => session.abort();
  const region = parent.ownerDocument.createElement("section");
  region.setAttribute("aria-label", "Private draft");
  parent.append(region);
  const timer = setTimeout(stop, expires - Date.now());
  lifetime.addEventListener("abort", () => {
    clearTimeout(timer);
    region.remove();
  }, { once: true });
  parent.ownerDocument.defaultView.addEventListener("pagehide", stop, { signal: lifetime, once: true });
  const live = () => region.isConnected && !lifetime.aborted && Date.now() < expires;
  async function authorized() {
    try { return live() && await current(lifetime) === true && live(); }
    catch { return false; }
  }

  try {
    const limits = Object.freeze({ ...defaultBudget, ...budget });
    const packet = await read(lifetime);
    check(live() && packet.bytes instanceof Uint8Array && packet.bytes.length > 0 &&
      packet.bytes.length <= Math.min(8 << 20, limits.moduleBytes) &&
      packet.signature instanceof Uint8Array && packet.signature.length === 64);
    const bytes = new Uint8Array(packet.bytes), signature = new Uint8Array(packet.signature);
    const { record } = packet;
    // No graph, wallet, optional permission channel, ranking service or
    // host-selected worker is forwarded. A declaration grants nothing.
    const host = {
      authority, budget: limits, releaseSignal: lifetime, grants: new Set(), pins: new Map(pins),
      status: async () => await authorized() ? "active" : "revoked",
    };
    const admission = await admit({ record, signature }, host, lifetime);
    const claim = JSON.parse(record);
    check(admission.publisher === publisher && admission.app === app && admission.expires === expires &&
      (!group || group.buildSha256 === admission.buildSha256) &&
      claim.route === "service-roc" && "content/raw-blake3-256." + claim.build === build &&
      await digest(bytes) === admission.buildSha256 && live());

    const draft = {
      disconnect: stop,
      async run({ actions }) {
        const result = await runIsolated({ bytes, record, signature, actions }, host);
        // Losing ownership, the session or a dependency during execution
        // must also suppress a completed reply and clear the old view.
        if (result.reason === "revoked" || !await authorized()) {
          stop();
          throw Error("preview-unavailable");
        }
        return result;
      },
    };
    const add = (tag, text) => {
      const element = parent.ownerDocument.createElement(tag);
      element.textContent = text;
      region.append(element);
      return element;
    };
    add("h2", "Private draft");
    add("p", (group ? "You trusted this group for one build. " : "Only you can preview this build. ") +
      "It is unpublished and scores do not count. No app permissions or hosted services are enabled.");
    add("p", "Preview ends at " + new Date(expires).toLocaleTimeString());
    add("p", "Build " + build).style.overflowWrap = "anywhere";
    add("p", "Wasm SHA-256 " + admission.buildSha256).style.overflowWrap = "anywhere";
    appendReleasePlayer(region, draft, { observe }, live, lifetime);
    return stop;
  } catch {
    stop();
    throw Error("preview-unavailable");
  }
}

// Mount only on the intended viewer's private page. The adapter binds
// authenticated requests to the invitation. Describing it releases no
// executable bytes. Only a deliberate activation can request trust.
export async function mountGroupPreview(parent, options) {
  const { signal, reader, invitation } = options;
  const row = Object.freeze({ ...await invitation.describe(signal) });
  check(!signal.aborted && parent.isConnected && row.viewer === reader &&
    /^g-[a-z0-9][a-z0-9-]{0,62}$/.test(row.publisher) && typeof row.group === "string" &&
    row.group.startsWith("group:") && typeof row.id === "string" && row.id.length > 0 &&
    Number.isSafeInteger(row.expires) && row.expires > Date.now() && row.expires <= Date.now() + 60_000);
  const doc = parent.ownerDocument;
  const panel = doc.createElement("section");
  panel.setAttribute("aria-label", "Group invitation");
  parent.append(panel);
  const add = (tag, text) => {
    const el = doc.createElement(tag);
    el.textContent = text;
    el.style.overflowWrap = "anywhere";
    panel.append(el);
    return el;
  };
  add("h2", "Preview from " + row.publisher);
  add("p", "Group identity " + row.group);
  add("p", row.namespace + "/" + row.path);
  add("p", "Build " + row.build);
  add("p", "Trust lasts until " + new Date(row.expires).toLocaleTimeString() +
    ". It grants no app permissions, group membership, hosting or release approval.");
  const accept = add("button", row.trusted ? "Open trusted draft" : "Trust this group for this draft");
  const revoke = add("button", "Revoke preview trust");
  accept.type = revoke.type = "button";
  const status = add("p", row.trusted ? "Trusted for this draft." : "Awaiting your decision.");
  status.setAttribute("role", "status");
  const slot = add("div", "");
  const session = new AbortController();
  const lifetime = AbortSignal.any([signal, session.signal]);
  const close = () => session.abort();
  const timer = setTimeout(close, row.expires - Date.now());
  lifetime.addEventListener("abort", () => {
    clearTimeout(timer);
    panel.remove();
  }, { once: true });
  doc.defaultView.addEventListener("pagehide", close, { once: true, signal: lifetime });
  let stopped = false;
  let stop;
  revoke.addEventListener("click", async event => {
    if (!event.isTrusted || revoke.disabled || !panel.isConnected) return;
    stopped = accept.disabled = revoke.disabled = true;
    stop?.();
    slot.replaceChildren();
    try {
      await invitation.revoke(row.id, lifetime);
      status.textContent = "Trust revoked.";
    } catch {
      revoke.disabled = false;
      status.textContent = "Draft closed. Retry to confirm revocation.";
    }
  }, { signal: lifetime });
  accept.addEventListener("click", async event => {
    if (!event.isTrusted || stopped || accept.disabled || !panel.isConnected) return;
    accept.disabled = true;
    try {
      if (!row.trusted) await invitation.trust(row.id, lifetime);
      if (stopped || lifetime.aborted) return;
      status.textContent = "Trusted for this draft.";
      stop = await mountDraft(slot, { ...options, signal: lifetime, preview: {
        ...row, read: invitation.read, current: invitation.current,
      } }, row);
      if (stopped) stop();
    } catch {
      if (!stopped) status.textContent = "This draft is unavailable.";
    }
  }, { signal: lifetime });
  return close;
}
