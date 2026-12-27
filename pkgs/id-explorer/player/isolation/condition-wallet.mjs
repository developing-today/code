// Mount one host wallet for a signed preference revision. A changed
// revision revokes the old session, including prompts and cached runs.
import { createLaunchPolicy } from "./launch.mjs";
import { conditionSettings } from "./condition-store.mjs";
import { connectedRelease } from "../../src/connected-release.mjs";
import { showLaunchGrants } from "./grant-view.mjs";

export async function conditionWallet(options) {
  const settings = conditionSettings(options);
  const snapshot = await settings.read();
  const { user, keys, prompt, append, now, windowMs } = options;
  const launchPolicy = createLaunchPolicy({ user, keys, prompt, append, now, windowMs,
    rideAlong: snapshot.rideAlong });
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
      if (!(host.releaseSignal instanceof AbortSignal)) throw Error("missing-release-channel");
      const releaseSignal = AbortSignal.any([snapshot.signal, host.releaseSignal]);
      return connectedRelease(catalog, identity, { ...host, launchPolicy, releaseSignal });
    },
  });
}
