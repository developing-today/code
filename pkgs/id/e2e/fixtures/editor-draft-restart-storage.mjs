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

  if (process.argv[3] === "--quota") {
    await useProfile(async (page) => {
      const cdp = await page.context().newCDPSession(page);
      await cdp.send("Storage.overrideQuotaForOrigin", { origin, quotaSize: 512 * 1024 });
      try {
        const { overrideActive } = await cdp.send("Storage.getUsageAndQuota", { origin });
        assert.equal(overrideActive, true);
        const result = await page.evaluate(async (record) => {
          const { DraftStore } = await import("/draft-store.mjs");
          const store = await DraftStore.open();
          try {
            await store.saveDraft(record.name, record.baseHash, record.doc, record.updatedAt);
            // Incompressible synthetic bytes exceed the real per-origin cap.
            const blocks = Array.from({ length: 32 }, () =>
              btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(32768)))),
            ).join("");
            let errorName;
            try {
              await store.saveDraft(record.name, record.baseHash, { oversized: blocks }, record.updatedAt + 1);
            } catch (error) {
              errorName = error.name;
            }
            return { errorName, saved: await store.loadDraft(record.name) };
          } finally {
            store.close();
          }
        }, expected);
        assert.deepEqual(result, { errorName: "QuotaExceededError", saved: expected });
      } finally {
        await cdp.send("Storage.overrideQuotaForOrigin", { origin });
        await cdp.detach();
      }
    });
    console.log("ID_EDITOR_DRAFT_REAL_QUOTA_OK");
  }

  if (process.argv[3] === "--origin-clear") {
    // Emulate complete site-data loss on the fixture's disposable origin.
    // This deliberately does not simulate Chromium's eviction policy.
    await useProfile(async (page) => {
      const cdp = await page.context().newCDPSession(page);
      try {
        await cdp.send("Storage.clearDataForOrigin", { origin, storageTypes: "all" });
      } finally {
        await cdp.detach();
      }
    });

    const replacement = { ...expected, baseHash: "replacement-base", updatedAt: expected.updatedAt + 1 };
    await useProfile(async (page) => {
      const result = await page.evaluate(async (record) => {
        const { DraftStore, draftSyncDecision } = await import("/draft-store.mjs");
        const store = await DraftStore.open();
        try {
          const old = await store.loadDraft(record.name);
          if (old !== null) return { old };
          return {
            old,
            decision: draftSyncDecision(old, record.baseHash),
            saved: await store.saveDraft(record.name, record.baseHash, record.doc, record.updatedAt),
          };
        } finally {
          store.close();
        }
      }, replacement);
      assert.deepEqual(result, { old: null, decision: "none", saved: replacement });
    });

    await useProfile(async (page) => {
      const reopened = await page.evaluate(async (name) => {
        const { DraftStore } = await import("/draft-store.mjs");
        const store = await DraftStore.open();
        try {
          return await store.loadDraft(name);
        } finally {
          store.close();
        }
      }, replacement.name);
      assert.deepEqual(reopened, replacement);
    });
    console.log("ID_EDITOR_DRAFT_ORIGIN_CLEAR_OK");
  }
} finally {
  if (server.listening) {
    const closed = once(server, "close");
    server.close();
    await closed;
  }
  await rm(profile, { recursive: true, force: true });
}
