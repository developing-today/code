// The aggregator's one canonical HTML escaper (#19280). Every module
// imports esc from here; render-core.ts re-exports it, so the existing
// render.ts / render-core.ts import surface is unchanged. This module
// imports nothing, so even modules with strict import contracts
// (ask.ts: no store, no fetch, no actions surface) can use it, and no
// import cycle is possible.
//
// Escapes the five HTML-significant characters, including the
// apostrophe (&#39;). Several pre-#19280 private copies omitted the
// apostrophe escape, which is safe only until a value lands in a
// single-quoted attribute or a JS string.
export function esc(s: unknown): string {
  return String(s ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}
