// Private, top-level host only. The host supplies a scoped name resolver,
// catalog and live session. There is no guest route or arbitrary object read.
import { resolveRelease } from "../../src/named-release.mjs";
import { appendReleasePlayer } from "./release-player.mjs";
import { showDemoCheck } from "./listing-check.mjs";

const mounted = new WeakMap();

export function requireListingRegion(region) {
  const doc = region.ownerDocument;
  if (!region.isConnected || doc !== globalThis.document || globalThis !== globalThis.top ||
      region === doc.body || region === doc.documentElement || !doc.body.contains(region))
    throw Error("trusted-host-required");
  return doc;
}

export async function showSourceListing(region, query, host) {
  const doc = requireListingRegion(region);
  mounted.get(region)?.();
  const own = () => mounted.get(region) === clear;
  const lifetime = new AbortController();
  const { signal } = lifetime;
  let release, clearDemo, sourceText;
  function clear() {
    if (!signal.aborted) lifetime.abort();
    // Also scrub text from a detached source pane held by the host.
    if (sourceText) sourceText.textContent = "";
    clearDemo?.();
    if (own()) {
      mounted.delete(region);
      region.replaceChildren();
    }
    release?.disconnect();
  }
  function current() {
    if (own() && region.isConnected && !signal.aborted && release.current()) return true;
    clear();
    return false;
  }
  function element(tag, text) {
    const el = doc.createElement(tag);
    if (text !== undefined) el.textContent = text;
    return el;
  }
  const watch = target => {
    if (target?.aborted) clear();
    else target?.addEventListener("abort", clear, { once: true, signal });
  };
  mounted.set(region, clear);
  globalThis.addEventListener("pagehide", clear, { once: true, signal });
  watch(host.releaseSignal);
  watch(host.signal);
  if (!own()) return clear;
  const message = element("p", "Checking release…");
  message.setAttribute("role", "status");
  region.replaceChildren(message);
  try {
    release = await resolveRelease(query, host);
    // A private host may bind its own Store row to the verified release.
    // Gate the entire surface, including source, demos and player controls.
    if (host.acceptListing && host.acceptListing(release) !== true) {
      clear();
      return clear;
    }
  } catch {
    if (release) clear();
    else if (own()) message.textContent = "Release unavailable";
    return clear;
  }
  if (!current()) return clear;
  watch(release.signal);
  if (!own()) return clear;

  const listing = element("section");
  listing.setAttribute("aria-label", "Application release");
  listing.style.overflowWrap = "anywhere";
  const route = {
    "service-roc": "Service-compiled Roc",
    reviewed: "Reviewed Wasm prebuilt",
    "first-party": "First-party Wasm prebuilt",
  }[release.route];
  const facts = element("dl");
  for (const [label, value] of [
    ["Publisher", release.publisher],
    ["Namespace", release.namespace],
    ["Name", release.name],
    ["Version", release.version || "Unversioned"],
    ["Signed binding", release.binding],
    ["Admission", route],
    ["Compiled artifact", release.artifact],
    ["Build SHA-256", release.buildSha256],
    ["Expected download", release.bootBytes ? release.bootBytes.toLocaleString("en-US") +
      " bytes for the cold boot pack, including the app, demos and packaged dependencies. " +
      "Excludes source, release metadata and later downloads." : release.compiledBytes.toLocaleString("en-US") +
      " bytes for the app before compression. Excludes boot packs, additional assets, source, demos and metadata."],
  ]) {
    const dd = element("dd");
    dd.append(element("bdi", value));
    facts.append(element("dt", label), dd);
  }
  listing.append(element("h2", release.app), facts,
    element("p", "Runtime isolation and resource limits apply to this build."));

  const source = element("section");
  source.setAttribute("aria-label", "Source");
  const unavailable = () => source.replaceChildren(element("p", "source not available"));
  if (!release.source) unavailable();
  else {
    // A same-document link opens this release's exact source in place.
    // Neither the source ID nor source bytes enter a URL or a blob handle.
    const link = element("a", "View Roc source");
    sourceText = element("pre");
    sourceText.id = "source-" + crypto.randomUUID();
    const pin = element("code", release.source);
    pin.id = sourceText.id + "-pin";
    sourceText.hidden = true;
    sourceText.tabIndex = 0;
    sourceText.style.whiteSpace = "pre-wrap";
    sourceText.setAttribute("aria-label", "Roc source text");
    link.href = "#" + sourceText.id;
    link.setAttribute("aria-controls", sourceText.id);
    link.setAttribute("aria-describedby", pin.id);
    link.setAttribute("aria-expanded", "false");
    link.style.display = "inline-block";
    link.style.paddingBlock = "0.875rem";
    const status = element("div");
    status.setAttribute("role", "status");
    let busy = false;
    link.addEventListener("click", async event => {
      event.preventDefault();
      if (!event.isTrusted || busy || !link.isConnected || !current()) return;
      if (!sourceText.hidden) {
        sourceText.replaceChildren();
        sourceText.hidden = true;
        link.textContent = "View Roc source";
        link.setAttribute("aria-expanded", "false");
        return;
      }
      busy = true;
      status.textContent = "Checking source access…";
      try {
        const item = await release.readSource();
        if (!current()) return;
        if (item.id !== release.source) throw Error("source");
        sourceText.textContent = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(item.bytes);
        status.replaceChildren();
        sourceText.hidden = false;
        link.textContent = "Hide Roc source";
        link.setAttribute("aria-expanded", "true");
      } catch {
        if (current()) unavailable();
      } finally {
        busy = false;
      }
    }, { signal });
    source.append(element("h3", "Source"), pin, element("br"),
      link, status, sourceText);
  }
  listing.append(source);

  const demos = element("section");
  demos.setAttribute("aria-label", "Demo replays");
  demos.append(element("h3", "Demo replays"),
    element("p", "Verify startup, save and reload, and offline replay in isolation."));
  const report = element("div");
  const controls = release.demos.map((id, index) => {
    const button = element("button", "Verify demo " + (index + 1));
    button.type = "button";
    button.style.minHeight = "44px";
    button.addEventListener("click", async event => {
      if (!event.isTrusted || !button.isConnected || button.disabled || !current()) return;
      for (const control of controls) control.disabled = true;
      clearDemo?.();
      // Adapt the existing host renderer. Only the signed manifest's ID
      // enters checkDemo. Guest data and unsigned status never reach the DOM.
      const stop = await showDemoCheck(report, {
        checkDemo: () => release.checkDemo(id),
      });
      if (!current()) { stop(); return; }
      clearDemo = stop;
      for (const control of controls) control.disabled = false;
    }, { signal });
    return button;
  });
  demos.append(...controls, report);
  listing.append(demos);
  // Only a trusted host can opt into the private command player.
  if (host.interactive) appendReleasePlayer(listing, release, host.interactive, current, signal);
  region.replaceChildren(listing);
  return clear;
}
