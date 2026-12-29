// Explicit Fleet test with staged release assets. Open the real Store and
// write through the signed-in graph API, then restart the entire runtime.
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { chromium } from "playwright-core";
import { launchLocal } from "../scripts/local-launchpad.mjs";
import { digest } from "../graph/pack.mjs";
import { signIn, ok } from "./launchpad-fixture.mjs";

const state = await mkdtemp(join(tmpdir(), "id-local-"));
const options = { port: 18923, state };
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
const chunkBytes = 256 * 1024;
const bytes = new Uint8Array(chunkBytes + 91);
for (let i = 0; i < bytes.length; i++) bytes[i] = (i * 13 + (i >> 8)) & 255;
let saved;
try {
  await assert.rejects(launchLocal({ ...options, port: 0 }), /Choose a port/);
  for (const phase of ["first", "reopen"]) {
    const { runtime, origin } = await launchLocal(options);
    try {
      const page = await browser.newPage({ ignoreHTTPSErrors: true, serviceWorkers: "block",
        viewport: { width: 390, height: 830 } });
      page.setDefaultTimeout(12_000);
      const errors = [];
      page.on("pageerror", error => errors.push(error.message));
      await page.route("**/*", route => new URL(route.request().url()).origin === origin ?
        route.continue() : route.abort());
      const response = await page.goto(origin + "/try/store/");
      assert.equal(response.status(), 200);
      await page.locator("#cards [data-id]").first().waitFor();
      const version = await page.evaluate(async () => (await fetch("/version")).json());
      assert.equal(version.version, "local");
      assert.deepEqual(errors, []);
      await page.close();

      const api = origin + "/try/graph/api";
      const request = (...args) => runtime.dispatchFetch(...args);
      assert.equal((await request(origin + "/version", { headers: { origin: "https://unrelated.test" } })).status, 403);
      if (phase === "first") {
        const { cookie } = await signIn(runtime, undefined, origin);
        const post = (path, body, headers = {}) => ok(request(api + "?upload=" + path,
          { method: "POST", headers: { origin, cookie, ...headers }, body }));
        const { uploadId } = await (await post("init", JSON.stringify({
          totalSize: bytes.length, chunkBytes, expectedHash: digest(bytes),
        }), { "content-type": "application/json" })).json();
        assert.ok(uploadId);
        for (let part = 0; part < 2; part++) {
          const body = bytes.slice(part * chunkBytes, (part + 1) * chunkBytes);
          await post("part&id=" + uploadId + "&part=" + part, body,
            { "content-type": "application/octet-stream", "content-length": String(body.length) });
        }
        saved = await (await post("complete&id=" + uploadId)).json();
        assert.equal(saved.byteLength, bytes.length);
        assert.equal(saved.chunkCount, 2);
      }
      const range = await request(api + "?blob=" + encodeURIComponent(saved.id), {
        headers: { range: "bytes=" + (chunkBytes - 20) + "-" + (chunkBytes + 19) },
      });
      assert.equal(range.status, 206);
      assert.deepEqual(new Uint8Array(await range.arrayBuffer()), bytes.slice(chunkBytes - 20, chunkBytes + 20));
      console.log("PASS", phase, version.version, saved.id, saved.byteLength);
    } finally {
      await runtime.dispose();
    }
  }
} finally {
  await browser.close();
  await rm(state, { recursive: true, force: true });
}
