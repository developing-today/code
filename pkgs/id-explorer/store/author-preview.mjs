// Private author surface. Never imported by the public Store or fed a
// listing. The host supplies its own admission key and authenticated
// preview adapter. The guest receives only text commands and local state.
import { digest } from "../src/run-evidence.mjs";
import { appendReleasePlayer } from "../player/isolation/release-player.mjs";
import { admit, defaultBudget, runIsolated } from "../player/isolation/sandbox.mjs";

function check(ok) {
  if (!ok) throw Error("preview-unavailable");
}

export async function mountAuthorPreview(parent, {
  signal, reader, authority, pins, budget, observe, preview,
}) {
  const { app, author, build, expires, read, current } = preview;
  check(!signal.aborted && parent.isConnected && reader === author && /^u-[0-9a-f]{64}$/.test(author) &&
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
    check(admission.publisher === author && admission.app === app && admission.expires === expires &&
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
    add("p", "Only you can preview this build. It is unpublished and scores do not count. " +
      "No app permissions or hosted services are enabled.");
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
