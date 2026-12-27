// Mount one host wallet for a signed preference revision. A changed
// revision revokes the old session, including prompts and cached runs.
import { createLaunchPolicy } from "./launch.mjs";
import { conditionSettings } from "./condition-store.mjs";
import { denialJournal } from "./denial-store.mjs";
import { standingJournal } from "./standing-journal.mjs";
import { connectedRelease } from "../../src/connected-release.mjs";
import { showLaunchGrants } from "./grant-view.mjs";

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
  const launchPolicy = createLaunchPolicy({ user, keys, prompt, append, now, windowMs,
    rideAlong: snapshot.rideAlong, launchBlocks: bind.launchBlocks, journal });
  function live() {
    if (snapshot.signal.aborted) throw Error("wallet-reopen-required");
  }
  return Object.freeze({
    signal: snapshot.signal,
    settings,
    show(region) {
      live();
      return showLaunchGrants(region, launchPolicy, options.signal, settings, snapshot.signal);
    },
    connect(catalog, identity, host) {
      live();
      const { publisher, app, buildSha256 } = identity;
      const controls = { ...host };
      if (!(controls.releaseSignal instanceof AbortSignal)) throw Error("missing-release-channel");
      const releaseSignal = AbortSignal.any([snapshot.signal, controls.releaseSignal]);
      if (controls.escalation) {
        const extra = { ...controls.escalation };
        const { appKey, prompt, retain } = extra;
        controls.escalation = { ...extra, ...bind({ publisher, app, appKey, prompt, retain }) };
      }
      return connectedRelease(catalog, { publisher, app, buildSha256 }, { ...controls, launchPolicy, releaseSignal });
    },
  });
}
