import { describe, expect, it } from "vitest";
import { assertConfiguredVersion, OAUTH_KV_NAMESPACE_ID, REQUIRED_SECRET_BINDINGS } from "../release-version.mjs";

const versionId = "12345678-1234-1234-1234-123456789abc";
const bindings = [
  { name: "OAUTH_KV", type: "kv_namespace", namespace_id: OAUTH_KV_NAMESPACE_ID },
  ...REQUIRED_SECRET_BINDINGS.map((name) => ({ name, type: "secret_text" })),
];

describe("desktop-commander release version bindings", () => {
  it("accepts the exact version with all secrets and the existing KV namespace", () => {
    expect(() => assertConfiguredVersion({ id: versionId, bindings }, versionId)).not.toThrow();
    expect(() =>
      assertConfiguredVersion({ result: { id: versionId, resources: { bindings } } }, versionId),
    ).not.toThrow();
  });

  it("rejects missing secret bindings before the candidate is staged", () => {
    const missingAccessClient = bindings.filter((binding) => binding.name !== "ACCESS_CLIENT_ID");
    expect(() => assertConfiguredVersion({ id: versionId, bindings: missingAccessClient }, versionId)).toThrow(
      "ACCESS_CLIENT_ID",
    );
  });

  it("rejects a changed KV namespace or a mismatched version id", () => {
    const wrongNamespace = bindings.map((binding) =>
      binding.name === "OAUTH_KV" ? { ...binding, namespace_id: "00000000000000000000000000000000" } : binding,
    );
    expect(() => assertConfiguredVersion({ id: versionId, bindings: wrongNamespace }, versionId)).toThrow(
      "OAUTH_KV namespace",
    );
    expect(() => assertConfiguredVersion({ id: versionId, bindings }, "87654321-1234-1234-1234-123456789abc")).toThrow(
      "different Worker version",
    );
  });
});
