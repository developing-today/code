// The release build compiles the authoritative Roc simulation once.
// Tests that exercise only the catalog need no generated assets.
import launchpad, { PublicLaunchpad as Catalog } from "./public";
import live from "../built/try/live/driftline.wasm";
import garden from "../built/try/garden/rules.wasm";
import compiled from "../built/try/realms/realm.wasm";

import { runServices } from "./run-evidence.mjs";
import catalog from "../built/try/player/catalog.json";
import wake from "../built/try/player/apps/aurora-reach-web.wasm";
import core0 from "../built/try/player/apps/asteroids-web.wasm";
import core1 from "../built/try/player/apps/space-invaders-web.wasm";
import core2 from "../built/try/player/apps/trio-drop-web.wasm";
import core3 from "../built/try/player/apps/bricks-web.wasm";
import core4 from "../built/try/player/apps/yacht-web.wasm";
import core5 from "../built/try/player/apps/pacifism-web.wasm";

const modules = new Map<string, WebAssembly.Module>([
  ["asteroids", core0],
  ["space-invaders", core1],
  ["trio-drop", core2],
  ["bricks", core3],
  ["yacht", core4],
  ["pacifism", core5],
]);

function withVerification(state: DurableObjectState, env: ConstructorParameters<typeof Catalog>[1]) {
  if (state.id.toString() !== env.STORE.idFromName("catalog").toString()) return env;
  const validators = Object.fromEntries(
    [...modules].map(([appId, module]) => {
      const hash = catalog.find((entry) => entry.id === appId)?.wasmSha256;
      if (!hash || !/^[0-9a-f]{64}$/.test(hash)) throw Error("Missing validator for " + appId);
      return [
        appId,
        { module, buildSha256: hash, validatorSha256: hash, revision: env.VERSION, abi: "id.roc-web-wasm/v1" },
      ];
    }),
  );
  return {
    ...env,
    RUN_SERVICES: runServices(state.storage, env.PACKAGES, env.RUN_ISSUER_ORIGIN),
    RUN_VALIDATORS: validators,
    // Aurora Reach hosts several games. Wake Rush has its own controls and
    // rules, so do not register this guest as a generic transcript validator.
    WAKE_VALIDATOR: {
      module: wake,
      buildSha256: catalog.find((entry) => entry.id === "aurora-reach")?.wasmSha256,
      revision: env.VERSION,
    },
  };
}

export class PublicLaunchpad extends Catalog {
  constructor(state: DurableObjectState, env: ConstructorParameters<typeof Catalog>[1]) {
    super(state, withVerification(state, env));
  }

  liveModule = live;
  realmModule = compiled;
  gardenModule = garden;
}

export { SuperWorld } from "../super/world.mjs";
export { CurrencyLedger } from "./payments/currency-ledger.mjs";
export default launchpad;
