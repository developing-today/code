// Private host entry only. The public Store build neither ships nor imports
// this module. No string in a catalog row can opt the page into execution.
import { createLaunchPolicy } from "../player/isolation/launch.mjs";
import { launchDialog } from "../player/isolation/launch-dialog.mjs";
import { showConnectedRelease } from "../player/isolation/release-client.mjs";
import { releaseQuery } from "../src/named-release.mjs";
import { attachPrivateChecklist } from "./store.mjs";

// Owned Checklist, built in a fresh Roc cache. Updating the binary requires
// a reviewed change here and a new approval and signed binding on the host.
const checklist = "8877b1ef1245e40e58e6f5e22ee1f4b05a44e65e9953e831ee02645088b08028";
const account = id => typeof id === "string" && /^u-[a-f0-9]{64}$/.test(id);

export function installChecklist({ signal, reader, publisher, app, approval, query: input, home,
  authority, budget: limits, wallet, connect, mountMetrics }) {
  const query = releaseQuery(input);
  if (!account(reader) || !account(publisher) || wallet?.owner !== reader ||
      !wallet.keys?.privateKey || !wallet.keys.publicKey || typeof wallet.append !== "function" ||
      !/^[a-f0-9]{64}$/.test(approval) || !/^[a-f0-9-]{36}$/.test(app) ||
      query.name !== "apps/checklist" || !query.pin || !query.version ||
      !authority || !limits?.source || typeof connect !== "function")
    throw Error("private-checklist-required");
  const keys = Object.freeze({ publicKey: wallet.keys.publicKey, privateKey: wallet.keys.privateKey });
  const { append } = wallet;
  const budget = Object.freeze({ ...limits });

  function matches(row) {
    return row.id === app && row.namespace === publisher && row.name === "checklist" &&
      row.version === query.version && row.sha256 === checklist && !row.launch;
  }

  function listing(region, selection) {
    const lifetime = AbortSignal.any([signal, selection]);
    const button = document.createElement("button");
    button.type = "button";
    button.className = "primary";
    button.textContent = "Open private Checklist";
    const state = document.createElement("p");
    state.setAttribute("role", "status");
    state.textContent = "Only this approved build runs here. A disconnected session will close.";
    const surface = document.createElement("div");
    const dashboard = document.createElement("div");
    region.append(button, state, surface, dashboard);

    button.addEventListener("click", async event => {
      if (!event.isTrusted || button.disabled || lifetime.aborted || !region.isConnected) return;
      button.disabled = true;
      state.textContent = "Checking the signed release…";
      const session = new AbortController();
      const live = AbortSignal.any([lifetime, session.signal]);
      let port, metrics, accepted;
      const finish = () => session.abort();
      const timeout = setTimeout(finish, 10_000);
      window.addEventListener("pagehide", finish, { once: true, signal: live });
      live.addEventListener("abort", () => {
        clearTimeout(timeout);
        try { metrics?.close(); } catch { /* telemetry cannot hold a session open */ }
        dashboard.replaceChildren();
        button.disabled = false;
        if (!lifetime.aborted) state.textContent = accepted ? "Private session closed." : "Release unavailable.";
      }, { once: true });
      try {
        const launchPolicy = createLaunchPolicy({ user: reader, keys, prompt: launchDialog(surface), append });
        port = await connect(live);
        clearTimeout(timeout);
        if (live.aborted || !region.isConnected) { port.close(); return finish(); }
        const close = await showConnectedRelease(surface, port, query, {
          reader, authority, home, signal: live, budget, launchPolicy,
          grants: new Set(["time.tick"]), pins: new Map(),
          // The client calls this only after name, signature, approval, catalog
          // and exact artifact verification. Never expose a mismatched player.
          acceptListing(release, record) {
            const claim = JSON.parse(record);
            if (live.aborted || !surface.isConnected || !release.current() ||
                release.route !== "first-party" || release.app !== app || release.publisher !== publisher ||
                release.buildSha256 !== checklist || claim.approval !== approval ||
                claim.priv.canAskFor.length || !claim.priv.noAdditional ||
                claim.priv.askedFor.some(scope => scope.op !== "time.tick")) return false;
            accepted = record;
            release.signal.addEventListener("abort", finish, { once: true, signal: live });
            return true;
          },
          interactive: {
            observe: (...args) => metrics?.observe(...args),
            trackFrames: () => metrics?.trackFrames?.(),
          },
        });
        if (!accepted || live.aborted || !surface.isConnected) { close(); return finish(); }
        state.textContent = "Connected to the approved Checklist build.";
        if (mountMetrics) {
          try {
            metrics = mountMetrics({ region: dashboard, signal: live, record: accepted, budget });
            if (live.aborted) metrics?.close();
          } catch { dashboard.replaceChildren(); }
        }
      } catch {
        port?.close();
        finish();
      }
    }, { signal: lifetime });
  }
  return attachPrivateChecklist({ signal, reader, matches, listing });
}
