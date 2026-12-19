// The release build compiles the authoritative Roc simulation once.
// Tests that exercise only the catalog need no generated assets.
import launchpad, { PublicLaunchpad as Catalog } from "./public";
import live from "../built/try/live/driftline.wasm";
import garden from "../built/try/garden/rules.wasm";
import compiled from "../built/try/realms/realm.wasm";

export class PublicLaunchpad extends Catalog {
  liveModule = live;
  realmModule = compiled;
  gardenModule = garden;
}

export { SuperWorld } from "../super/world.mjs";
export default launchpad;
