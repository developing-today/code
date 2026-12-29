// Validate the bindings on an uploaded id-nav Worker version before
// it is staged or promoted. This module never performs Cloudflare
// requests. Mirrors pkgs/mcpx/worker/release-version.mjs.
//
// The Worker is useless and unsafe without its two bindings: the
// ID_NAV_SERVICE_TOKEN secret (it fails closed without one, so a
// version missing it would take the surface down) and the SNAPSHOTS
// R2 bucket it reads the current snapshot from.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

export const SNAPSHOTS_BUCKET_NAME = "id-nav-snapshots";
export const REQUIRED_SECRET_BINDINGS = ["ID_NAV_SERVICE_TOKEN"];

const VERSION_ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export function assertConfiguredVersion(payload, requestedId) {
  if (typeof requestedId !== "string" || !VERSION_ID.test(requestedId)) {
    throw new Error("release requires a full Worker version UUID");
  }
  const version = payload?.result ?? payload;
  if (version?.id !== requestedId && version?.version_id !== requestedId) {
    throw new Error(`Cloudflare returned a different Worker version than requested (${requestedId})`);
  }
  const bindings = [
    ...(Array.isArray(version.bindings) ? version.bindings : []),
    ...(Array.isArray(version.resources?.bindings) ? version.resources.bindings : []),
  ];
  for (const name of REQUIRED_SECRET_BINDINGS) {
    if (!bindings.some((binding) => binding?.name === name && binding.type === "secret_text")) {
      throw new Error(`version ${requestedId} is missing required secret binding ${name}`);
    }
  }
  if (
    !bindings.some(
      (binding) =>
        binding?.name === "SNAPSHOTS" &&
        binding.type === "r2_bucket" &&
        binding.bucket_name === SNAPSHOTS_BUCKET_NAME,
    )
  ) {
    throw new Error(`version ${requestedId} does not retain the configured SNAPSHOTS R2 bucket`);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const [, , mode, path, expectedId] = process.argv;
  if (mode !== "verify-version" || !path || !expectedId) {
    throw new Error("usage: release-version.mjs verify-version <json-path> <version-id>");
  }
  assertConfiguredVersion(JSON.parse(readFileSync(path, "utf8")), expectedId);
  process.stdout.write(`verified version ${expectedId} has required secrets and SNAPSHOTS\n`);
}
