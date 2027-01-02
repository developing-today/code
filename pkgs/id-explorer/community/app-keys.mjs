// Private backups are an allowlist of actual per-app slots. Never scan by
// arbitrary prefix. In particular, party hosts, invites, sign-in state and
// other owners' cache entries must not be accepted as ordinary save names.
const keys = new Set([
  "id.summit.v1.summit-circuit", "id.summit.v1.powder-gates", "id.summit.v1.powerboat", "id.summit.v1.windward", "id.summit.v1.skyline-roll",
  "id.crew.v1", "id.tables.workspace.v1", "id.sky-courier.v1", "id.signal-loom.best.v1",
  "id.reach.v1", "id.reach.sprint.v1", "aurora.lastRescue.v1", "aurora.wake.v1", "aurora.wake.records.v1",
  "id.live.personal.v1.driftline", "id-midway/players/v1",
  "id.loomdeep.lantern.LT1", "id.loomdeep.lantern.livery", "id.loomdeep.hollow.selected",
  "id.skins.v1.pacifism/pilot", "id.pacifism.settings.v1", "id.sprite-studio.packs.v1",
]);

// Require an explicit decision for new calculators. Tests compare these
// names against the complete Everyday catalog in starter/tools.mjs.
for (const id of [
  "bill-split", "recipe-scaler", "unit-price", "savings-goal", "sale-price", "trip-cost",
  "shift-hours", "paint-plan", "floor-pack", "drive-time", "power-cost", "focus-blocks",
  "reading-pace", "print-fit",
]) {
  keys.add("id.everyday.v1." + id);
  keys.add("id.everyday.workspace.v1." + id);
}
for (let town = 0; town < 3; town++) {
  keys.add("id.loomdeep.hollow.v1." + town);
  keys.add("id.loomdeep.hollow.selected.pin." + town);
}
for (let world = 1; world <= 64; world++) {
  keys.add("id.loomdeep.solo.vale.v1." + world);
  for (let track = 0; track < 3; track++) keys.add("id.vale.time.v1." + world + "." + track);
}

export function appKey(name) {
  return keys.has(name);
}
