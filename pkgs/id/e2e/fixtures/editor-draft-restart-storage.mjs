// Explicit Fleet oracle: one real editor draft store and a disposable browser profile.
import assert from "node:assert/strict";
import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "@playwright/test";

const bundlePath = process.argv[2];
assert.ok(bundlePath, "pass the compiled draft-store.ts browser module");
const bundle = await readFile(bundlePath);
const profile = await mkdtemp(join(tmpdir(), "id-editor-draft-restart-"));
const server = createServer((request, response) => {
  if (request.url === "/draft-store.mjs") {
    response.writeHead(200, { "content-type": "text/javascript", "cache-control": "no-store" });
    return response.end(bundle);
  }
  if (request.url === "/") {
    response.writeHead(200, { "content-type": "text/html", "cache-control": "no-store" });
    return response.end("<!doctype html><html lang=en><title>Draft storage oracle</title>");
  }
  response.writeHead(404).end();
});

try {
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const origin = "http://127.0.0.1:" + server.address().port;
  const expected = {
    name: "fixture.md",
    baseHash: "fixture-base",
    doc: { type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text: "Synthetic café" }] }] },
    updatedAt: 123,
  };
  async function useProfile(action) {
    const context = await chromium.launchPersistentContext(profile, { headless: true });
    try {
      const page = context.pages()[0] ?? await context.newPage();
      await page.goto(origin);
      return await action(page);
    } finally {
      await context.close();
    }
  }

  await useProfile(async (page) => {
    const saved = await page.evaluate(async (record) => {
      const { DraftStore } = await import("/draft-store.mjs");
      const store = await DraftStore.open();
      try {
        assertNeverExisting(await store.loadDraft(record.name));
        return await store.saveDraft(record.name, record.baseHash, record.doc, record.updatedAt);
      } finally {
        store.close();
      }
      function assertNeverExisting(draft) {
        if (draft !== null) throw new Error("disposable profile unexpectedly contained fixture draft");
      }
    }, expected);
    assert.deepEqual(saved, expected);
  });

  await useProfile(async (page) => {
    const reopened = await page.evaluate(async (record) => {
      const { DraftStore, draftSyncDecision } = await import("/draft-store.mjs");
      const store = await DraftStore.open();
      try {
        const draft = await store.loadDraft(record.name);
        return { draft, same: draftSyncDecision(draft, record.baseHash), changed: draftSyncDecision(draft, "other-base") };
      } finally {
        store.close();
      }
    }, expected);
    assert.deepEqual(reopened, { draft: expected, same: "sync", changed: "conflict" });
  });
  console.log("ID_EDITOR_DRAFT_PROFILE_RESTART_OK");
} finally {
  if (server.listening) {
    const closed = once(server, "close");
    server.close();
    await closed;
  }
  await rm(profile, { recursive: true, force: true });
}
