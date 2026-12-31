/**
 * Static built-in Option 1 (`id.vm-watch/v1`) pattern and descriptor index.
 * Pure portable ESM (Node, Browser, Cloudflare Workers `workerd` — zero `node:*`).
 */

import { BUILTIN_WATCH_PATTERNS } from "./patterns.mjs";
import { FIXTURE_WATCH_DESCRIPTORS } from "./descriptors-fixtures.mjs";
import { VENDORED_WATCH_DESCRIPTORS } from "./descriptors-vendored.mjs";
import { GENERATED_VENDORED_WATCH_DESCRIPTORS } from "./descriptors-vendored-generated.mjs";

export { BUILTIN_WATCH_PATTERNS } from "./patterns.mjs";
export { FIXTURE_WATCH_DESCRIPTORS } from "./descriptors-fixtures.mjs";
export { VENDORED_WATCH_DESCRIPTORS } from "./descriptors-vendored.mjs";
export { GENERATED_VENDORED_WATCH_DESCRIPTORS } from "./descriptors-vendored-generated.mjs";

export const BUILTIN_WATCH_DESCRIPTORS = Object.freeze([
  ...FIXTURE_WATCH_DESCRIPTORS,
  ...VENDORED_WATCH_DESCRIPTORS,
  ...GENERATED_VENDORED_WATCH_DESCRIPTORS,
]);
