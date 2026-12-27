// Validate the bindings on an uploaded mcpx Worker version before it is
// staged or promoted. This module never performs Cloudflare requests.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

export const OAUTH_KV_NAMESPACE_ID = "11eb93dc9fa24087ae57b12483dc6172";
export const REQUIRED_SECRET_BINDINGS = [
  "ACCESS_CLIENT_ID",
  "ACCESS_CLIENT_SECRET",
  "MACHINE_BEARER",
];
// Staged hosted gateway bindings (#32235, #32388); promote into
// REQUIRED_SECRET_BINDINGS once populated in GitHub mcpx-production.
export const OPTIONAL_SECRET_BINDINGS = [
  "FLEET_HOSTED_BASE",
  "FLEET_HOSTED_SERVICE_TOKEN",
];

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
  if (!bindings.some((binding) =>
    binding?.name === "OAUTH_KV" &&
    binding.type === "kv_namespace" &&
    binding.namespace_id === OAUTH_KV_NAMESPACE_ID
  )) {
    throw new Error(`version ${requestedId} does not retain the configured OAUTH_KV namespace`);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const [, , mode, path, expectedId] = process.argv;
  if (mode !== "verify-version" || !path || !expectedId) {
    throw new Error("usage: release-version.mjs verify-version <json-path> <version-id>");
  }
  assertConfiguredVersion(JSON.parse(readFileSync(path, "utf8")), expectedId);
  process.stdout.write(`verified version ${expectedId} has required secrets and OAUTH_KV\n`);
}
