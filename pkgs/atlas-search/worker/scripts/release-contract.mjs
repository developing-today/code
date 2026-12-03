#!/usr/bin/env node
// Offline Atlas cf Versions response checks. This file makes no network
// requests, uploads no code, and never reads a secret value.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const VERSION_ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const HOT_CACHE_ID = "38a3e95d-163b-49f9-abf4-eeea4cf77cbb";
const SECRET_BINDINGS = ["GATE_TOKEN", "SERVICE_TOKEN", "ACCESS_CLIENT_ID", "ACCESS_CLIENT_SECRET"];

function usageError(message) {
  console.error(`atlas-search release contract: ${message}`);
  console.error("usage: release-contract.mjs upload-id <cf-output> | verify-version <version-json> <version-id>");
  process.exit(2);
}

export function uploadedVersionId(output) {
  const rows = String(output ?? "").trim().split(/\r?\n/);
  if (rows.length !== 1 || rows[0] === "") throw new Error("cf upload receipt must contain exactly one JSON object");
  const receipt = JSON.parse(rows[0]);
  if (
    receipt?.type !== "version-upload" ||
    receipt.version !== 1 ||
    receipt.worker_name !== "atlas-search" ||
    receipt.worker_name_overridden !== false ||
    !VERSION_ID.test(receipt.version_id ?? "")
  ) {
    throw new Error("cf upload receipt is not the exact Atlas Worker version");
  }
  return receipt.version_id.toLowerCase();
}

export function verifyVersion(payload, expectedId) {
  if (!VERSION_ID.test(expectedId ?? "")) throw new Error("expected version id must be a UUID");
  const version = payload?.result ?? payload;
  if (version?.id?.toLowerCase() !== expectedId.toLowerCase()) {
    throw new Error(`Cloudflare returned a version other than ${expectedId}`);
  }
  const bindings = [
    ...(Array.isArray(version.bindings) ? version.bindings : []),
    ...(Array.isArray(version.resources?.bindings) ? version.resources.bindings : []),
  ];
  for (const name of SECRET_BINDINGS) {
    if (!bindings.some((binding) => binding?.name === name && binding.type === "secret_text")) {
      throw new Error(`version is missing required secret binding ${name}`);
    }
  }
  if (!bindings.some((binding) =>
    binding?.name === "QUERY_CACHE" && ["durable_object_namespace", "durable_object"].includes(binding.type)
  )) {
    throw new Error("version is missing the QueryCache Durable Object binding");
  }
  if (!bindings.some((binding) =>
    binding?.name === "HOT_CACHE" && ["d1", "d1_database"].includes(binding.type) &&
    (binding.id === HOT_CACHE_ID || binding.database_id === HOT_CACHE_ID)
  )) {
    throw new Error("version does not carry the atlas-hot-cache D1 database binding");
  }
  if (!bindings.some((binding) => binding?.name === "HOT_CACHE_ENABLED" && binding.text === "false")) {
    throw new Error("version did not retain the flag-off HOT_CACHE_ENABLED value");
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const args = process.argv.slice(2);
  const [mode, file, expectedId] = args;
  if (mode === "upload-id" && args.length === 2) {
    process.stdout.write(`${uploadedVersionId(readFileSync(file, "utf8"))}\n`);
  } else if (mode === "verify-version" && args.length === 3) {
    verifyVersion(JSON.parse(readFileSync(file, "utf8")), expectedId);
    process.stdout.write(`verified Atlas version ${expectedId} bindings\n`);
  } else {
    usageError("unaccounted or missing arguments");
  }
}
