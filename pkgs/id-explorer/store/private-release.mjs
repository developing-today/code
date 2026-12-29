// Private host entry only. The public Store build neither ships nor imports
// this module. No string in a catalog row can opt the page into execution.
import { createLaunchPolicy } from "../player/isolation/launch.mjs";
import { showLaunchGrants } from "../player/isolation/grant-view.mjs";
import { launchDialog } from "../player/isolation/launch-dialog.mjs";
import { showConnectedRelease } from "../player/isolation/release-client.mjs";
import { releaseQuery } from "../src/named-release.mjs";
import { digest } from "../graph/pack.mjs";
import { attachPrivateRelease } from "./store.mjs";

// Owned Checklist, built in a fresh Roc cache. Updating the binary requires
// a reviewed change here and a new approval and signed binding on the host.
const checklist = "8877b1ef1245e40e58e6f5e22ee1f4b05a44e65e9953e831ee02645088b08028";
const account = id => typeof id === "string" && /^u-[a-f0-9]{64}$/.test(id);

const hash = id => typeof id === "string" && /^[a-f0-9]{64}$/.test(id);
const encode = new TextEncoder();

// The original Checklist host remains a separate, narrowly pinned profile.
export function installChecklist(options) {
  const { approval } = options;
  if (!hash(approval)) throw Error("private-checklist-required");
  return install(options, {
    mode: "checklist", name: "checklist", route: "first-party", buildSha256: checklist,
    title: "Checklist", grants: new Set(["time.tick"]), pins: new Map(),
    accepts(record) {
      const claim = JSON.parse(record);
      return claim.approval === approval && !claim.priv.canAskFor.length && claim.priv.noAdditional &&
        claim.priv.askedFor.every(scope => scope.op === "time.tick");
    },
  });
}

// Only the authenticated host supplies this selection and grant ceiling.
// Pin the whole admission so a renewed approval or privilege change needs
// a newly provisioned stage, even if the module digest stays the same.
export function installPrivateRelease(options) {
  const { name, route, buildSha256, admissionId, grants, pins } = options;
  if (!["reviewed", "service-roc"].includes(route) || !hash(buildSha256) ||
      typeof name !== "string" || !/^[a-z0-9][a-z0-9_-]{0,127}$/.test(name) ||
      typeof admissionId !== "string" || !/^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(admissionId) ||
      !(grants instanceof Set) || !(pins instanceof Map) ||
      [...grants].some(key => typeof key !== "string") ||
      [...pins].some(([id, sha]) => typeof id !== "string" || !hash(sha)))
    throw Error("private-release-required");
  return install(options, {
    mode: "approved", name, route, buildSha256, title: "app",
    grants: new Set(grants), pins: new Map(pins),
    accepts: record => digest(encode.encode(record)) === admissionId,
  });
}

function install({ signal, reader, publisher, app, query: input, home,
  authority, budget: limits, wallet, connect, mountMetrics }, profile) {
  const query = releaseQuery(input);
  if (!account(reader) || !account(publisher) || wallet?.owner !== reader ||
      !wallet.keys?.privateKey || !wallet.keys.publicKey || typeof wallet.append !== "function" ||
      typeof app !== "string" || !/^[a-f0-9-]{36}$/.test(app) ||
      query.name !== "apps/" + profile.name || !query.pin || !query.version ||
      !authority || !limits?.source || typeof connect !== "function")
    throw Error("private-release-required");
  const keys = Object.freeze({ publicKey: wallet.keys.publicKey, privateKey: wallet.keys.privateKey });
  const { append } = wallet;
  const budget = Object.freeze({ ...limits });

  // A new port proves that the release is still available. It does not
  // create another wallet. Keep only this reader's decisions in memory,
  // never the release, its bytes, the worker, or its session snapshot.
  const appSurface = document.createElement("div");
  let policy;

  function matches(row) {
    return row.id === app && row.namespace === publisher && row.name === profile.name &&
      row.version === query.version && row.sha256 === profile.buildSha256 && !row.launch;
  }

  function listing(region, selection) {
    const lifetime = AbortSignal.any([signal, selection]);
    const button = document.createElement("button");
    button.type = "button";
    button.className = "primary";
    button.textContent = "Open private " + profile.title;
    const state = document.createElement("p");
    state.setAttribute("role", "status");
    state.textContent = "Only this approved build runs here. A disconnected session will close.";
    const surface = document.createElement("div");
    const dashboard = document.createElement("div");
    const permissions = document.createElement("div");
    appSurface.replaceChildren(surface);
    region.append(button, state, appSurface, dashboard, permissions);
    let view;
    // Store inserts the selected listing at the end of this render. Restore
    // its wallet controls once attached, even if the release is now offline.
    queueMicrotask(() => {
      if (!lifetime.aborted && permissions.isConnected && policy?.list().length)
        view ??= showLaunchGrants(permissions, policy, lifetime);
    });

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
        policy ??= createLaunchPolicy({ user: reader, keys, prompt: launchDialog(appSurface), append });
        const launchPolicy = policy;
        port = await connect(live);
        clearTimeout(timeout);
        if (live.aborted || !region.isConnected) { port.close(); return finish(); }
        const close = await showConnectedRelease(surface, port, query, {
          reader, authority, home, signal: live, budget, launchPolicy,
          grants: profile.grants, pins: profile.pins,
          // The client calls this only after name, signature, approval, catalog
          // and exact artifact verification. Never expose a mismatched player.
          acceptListing(release, record) {
            if (live.aborted || !surface.isConnected || !release.current() ||
                release.route !== profile.route || release.app !== app || release.publisher !== publisher ||
                release.name !== query.name || release.namespace !== query.namespace || release.version !== query.version ||
                release.binding !== query.pin.binding || release.manifest !== query.pin.target ||
                release.buildSha256 !== profile.buildSha256 || !profile.accepts(record)) return false;
            accepted = record;
            release.signal.addEventListener("abort", () => {
              if (release.signal.reason !== "disconnected" && policy === launchPolicy) {
                // A withdrawn or expired binding cannot carry its grant
                // into a restored publication, even for identical bytes.
                policy = undefined;
                view?.close();
                view = undefined;
              }
              finish();
            }, { once: true, signal: live });
            return true;
          },
          interactive: {
            observe: (...args) => metrics?.observe(...args),
            trackFrames: () => metrics?.trackFrames?.(),
          },
        });
        if (!accepted || live.aborted || !surface.isConnected) { close(); return finish(); }
        view ??= showLaunchGrants(permissions, launchPolicy, lifetime);
        state.textContent = "Connected to the approved " + profile.title + " build.";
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
  return attachPrivateRelease({ signal, reader, mode: profile.mode, matches, listing });
}
