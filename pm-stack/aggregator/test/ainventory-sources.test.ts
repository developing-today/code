import { expect, test } from "bun:test";
import { AINVENTORY_SOURCES_PATH, fetchAinventorySources } from "../src/ainventory-sources.ts";

const BATCH = "22222222-2222-4222-8222-222222222222";

test("reads only the authenticated fleet-hosted D1 source projection", async () => {
  let observedUrl = "";
  let observedInit: RequestInit | undefined;
  const rows = [{ importBatch: BATCH, name: "workbook", importedAt: "2026-12-02T00:00:00Z", driveModifiedAt: null }];
  const result = await fetchAinventorySources({
    token: "fixture-token",
    baseUrl: "https://fleet-hosted.test/",
    fetchImpl: async (url, init) => {
      observedUrl = url;
      observedInit = init;
      return Response.json({ route: "fleet-config-ainventory-sources", batches: rows });
    },
  });
  expect(observedUrl).toBe(`https://fleet-hosted.test${AINVENTORY_SOURCES_PATH}`);
  expect(observedInit?.method).toBe("GET");
  expect(new Headers(observedInit?.headers).get("authorization")).toBe("Bearer fixture-token");
  expect(observedInit?.body).toBeUndefined();
  expect(result).toEqual(rows);
});

test("fails closed for non-success and malformed registry responses", async () => {
  await expect(fetchAinventorySources({ token: "x", fetchImpl: async () => new Response(null, { status: 401 }) }))
    .rejects.toThrow("HTTP 401");
  await expect(fetchAinventorySources({
    token: "x",
    fetchImpl: async () => Response.json({ route: "fleet-config-ainventory-sources", batches: [{ importBatch: "bad" }] }),
  })).rejects.toThrow("malformed batch list");
});
