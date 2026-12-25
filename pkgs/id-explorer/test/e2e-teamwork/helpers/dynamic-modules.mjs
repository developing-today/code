// Dynamic module loaders for upcoming M3/M4 modules so test files parse and
// execute cleanly before those milestones land, while FAILING LOUDLY with
// descriptive requirement assertions whenever a required module or export is missing.

import assert from "node:assert/strict";

const CLI_SPRITES_PATH = "../../../player/club/cli-sprites.mjs";
const VIRTUAL_STICK_PATH = "../../../player/virtual-stick.mjs";

export async function loadCliSprites() {
  let mod;
  try {
    mod = await import(CLI_SPRITES_PATH);
  } catch (err) {
    assert.fail(
      `F11 not implemented: pkgs/id-explorer/player/club/cli-sprites.mjs could not be loaded (${err?.code || err?.message || err})`,
    );
  }
  for (const name of [
    "CLI_GAME_TYPES",
    "CLI_SPRITE_LIBRARY",
    "resolveCliGameType",
    "resolveCliSprite",
    "drawPixelSprite",
  ]) {
    assert.ok(
      Object.hasOwn(mod, name) && mod[name] !== undefined,
      `F11 contract violation: player/club/cli-sprites.mjs is missing required export "${name}"`,
    );
  }
  return mod;
}

export async function loadVirtualStick() {
  let mod;
  try {
    mod = await import(VIRTUAL_STICK_PATH);
  } catch (err) {
    assert.fail(
      `F17 not implemented: pkgs/id-explorer/player/virtual-stick.mjs could not be loaded (${err?.code || err?.message || err})`,
    );
  }
  for (const name of [
    "PAD_STYLE_KEY",
    "getPadStyle",
    "setPadStyle",
    "quantizeStick",
    "createVirtualStick",
  ]) {
    assert.ok(
      Object.hasOwn(mod, name) && mod[name] !== undefined,
      `F17 contract violation: player/virtual-stick.mjs is missing required export "${name}"`,
    );
  }
  return mod;
}
