import assert from "node:assert/strict";
import test from "node:test";
import { uploadedVersionId, verifyVersion } from "./release-contract.mjs";

const VERSION = "c6c26eb4-96b1-4f72-b800-e51e737905b0";
const HOT_CACHE_ID = "38a3e95d-163b-49f9-abf4-eeea4cf77cbb";

function version(bindings = [
  ...["GATE_TOKEN", "SERVICE_TOKEN", "ACCESS_CLIENT_ID", "ACCESS_CLIENT_SECRET"].map((name) => ({ name, type: "secret_text" })),
  { name: "QUERY_CACHE", type: "durable_object_namespace", class_name: "QueryCache" },
  { name: "HOT_CACHE", type: "d1", id: HOT_CACHE_ID },
  { name: "HOT_CACHE_ENABLED", type: "plain_text", text: "false" },
]) {
  return { id: VERSION, resources: { bindings } };
}

test("extracts the exact version id printed by cf", () => {
  const receipt = {
    type: "version-upload",
    version: 1,
    worker_name: "atlas-search",
    worker_name_overridden: false,
    version_id: VERSION,
  };
  assert.equal(uploadedVersionId(JSON.stringify(receipt) + "\n"), VERSION);
});

test("rejects an upload receipt for another Worker or an overridden Worker name", () => {
  assert.throws(
    () => uploadedVersionId(JSON.stringify({ type: "version-upload", version: 1, worker_name: "pkarr", worker_name_overridden: false, version_id: VERSION })),
    /exact Atlas Worker version/,
  );
  assert.throws(
    () => uploadedVersionId(JSON.stringify({ type: "version-upload", version: 1, worker_name: "atlas-search", worker_name_overridden: true, version_id: VERSION })),
    /exact Atlas Worker version/,
  );
});

test("accepts a candidate only with required secret, DO, D1 and flag-off bindings", () => {
  assert.doesNotThrow(() => verifyVersion(version(), VERSION));
});

test("fails closed if a runtime secret is absent", () => {
  const bindings = version().resources.bindings.filter((binding) => binding.name !== "SERVICE_TOKEN");
  assert.throws(() => verifyVersion(version(bindings), VERSION), /SERVICE_TOKEN/);
});

test("fails closed if the candidate dropped the Atlas D1 binding", () => {
  const bindings = version().resources.bindings.filter((binding) => binding.name !== "HOT_CACHE");
  assert.throws(() => verifyVersion(version(bindings), VERSION), /atlas-hot-cache/);
});
