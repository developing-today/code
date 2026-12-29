import { rememberVisit } from "./recents.mjs";

function visit() {
  try { rememberVisit(new URL(location.href), localStorage); }
  catch { /* Storage may be disabled, full or sandboxed. */ }
}
visit();
window.addEventListener("pageshow", event => { if (event.persisted) visit(); });
