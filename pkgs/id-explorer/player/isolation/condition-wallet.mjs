// Mount one host wallet for a signed preference revision. A changed
// revision revokes the old session, including prompts and cached runs.
import { createLaunchPolicy } from "./launch.mjs";
import { conditionSettings } from "./condition-store.mjs";
import { denialJournal } from "./denial-store.mjs";
import { permissionLimits } from "./permission-limits.mjs";
import { keptGrants } from "./kept-grants.mjs";
import { standingJournal } from "./standing-journal.mjs";
import { connectedRelease } from "../../src/connected-release.mjs";
import { showLaunchGrants } from "./grant-view.mjs";

const readers = new WeakMap();

// Private host assembly only. The wallet must belong to this authenticated
// reader and have its own durable journal for signed app use.
export function readerControls(wallet, reader, identity, host) {
  const bind = readers.get(wallet);
  if (!bind) throw Error("wallet-unavailable");
  return bind(reader, identity, host);
}

export async function conditionWallet(input) {
  // Capture one principal and signing pair before awaiting private storage.
  const options = { ...input };
  if (options.standing) options.standing = { ...options.standing };
  const { privateKey, publicKey } = options.keys;
  options.keys = Object.freeze({ privateKey, publicKey });
  const settings = conditionSettings(options);
  const snapshot = await settings.read();
  const { user, keys, prompt, append, now, windowMs } = options;
  const bind = denialJournal({ actor: user, publicKey, signal: snapshot.signal,
    store: options.denialStore, report: options.report });
  const journal = options.standing ? standingJournal({ ...options.standing, user, keys, signal: snapshot.signal }) : undefined;
  const limits = journal && permissionLimits({ ...options.standing, user, signal: snapshot.signal });
  const kept = journal && keptGrants({ ...options.standing, user, keys, now, signal: snapshot.signal, blocked: bind.blocked });
  const launchPolicy = createLaunchPolicy({ user, keys, prompt, append, now, windowMs,
    rideAlong: snapshot.rideAlong, launchBlocks: bind.launchBlocks, journal });
  function live() {
    if (snapshot.signal.aborted) throw Error("wallet-reopen-required");
  }
  const wallet = Object.freeze({
    signal: snapshot.signal,
    settings,
    show(region) {
      live();
      return showLaunchGrants(region, launchPolicy, options.signal, settings, snapshot.signal, kept);
    },
    connect(catalog, identity, host) {
      return connectedRelease(catalog, identity, controlsFor(identity, host));
    },
  });
  if (journal) readers.set(wallet, (reader, identity, host) => {
    if (!launchPolicy.owns(reader)) throw Error("wallet-unavailable");
    return controlsFor(identity, host);
  });
  return wallet;

  function controlsFor(identity, host) {
    live();
    const { publisher, app } = identity;
    const controls = { ...host };
    if (!(controls.releaseSignal instanceof AbortSignal)) throw Error("missing-release-channel");
    const releaseSignal = AbortSignal.any([snapshot.signal, controls.releaseSignal]);
    if (controls.escalation) {
      const extra = { ...controls.escalation };
      const { appKey, prompt, retain } = extra;
      const authority = async () => {
        const raw = new Uint8Array(await crypto.subtle.exportKey("raw", controls.authority));
        return Array.from(raw, b => b.toString(16).padStart(2, "0")).join("");
      };
      const graph = controls.publicGraph?.policy ?? null;
      controls.escalation = { ...extra, ...bind({ publisher, app, appKey, prompt, retain }),
        requestLimits: controls.launchDelegate ? limits : undefined,
        kept: kept?.bind({ publisher, app, appKey, graph, authority, delegate: controls.launchDelegate }) };
    }
    return { ...controls, launchPolicy, releaseSignal };
  }
}
