// Stable names for the original docks and each new independent SQLite shard.
export const lastDock = 64;

// Zero denotes a missing/invalid destination. Only the UI may default it.
export function dockNumber(raw) {
  return /^[1-9][0-9]?$/.test(raw) && Number(raw) <= lastDock ? Number(raw) : 0;
}
