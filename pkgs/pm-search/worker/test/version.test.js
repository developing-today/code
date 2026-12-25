import { expect, test } from "bun:test";
import worker from "../src/worker.js";

test("/version reports the exact source commit supplied by the release gate", async () => {
  const commit = "a".repeat(40);
  const response = await worker.fetch(
    new Request("https://pm-search-door.test/version"),
    { VERSION: commit, CF_VERSION_METADATA: { id: "cloudflare-version-id" } },
    {},
  );

  expect(response.status).toBe(200);
  expect(await response.json()).toEqual({
    ok: true,
    service: "pm-search-door",
    version: commit,
  });
});
