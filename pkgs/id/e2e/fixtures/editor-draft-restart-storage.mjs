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

  if (process.argv[3] === "--quota-eviction") {
    // Only the fixture origin/profile contains these synthetic documents.
    const oldName = "fixture-old-large.md";
    const keepName = "fixture-newer-small.md";
    const latestName = "fixture-latest.md";
    await useProfile(async (page) => {
      const cdp = await page.context().newCDPSession(page);
      // Set the cap before writing either large record so Chromium's quota
      // accounting observes both allocations in the same live context.
      await cdp.send("Storage.overrideQuotaForOrigin", { origin, quotaSize: 864 * 1024 });
      try {
        assert.equal((await cdp.send("Storage.getUsageAndQuota", { origin })).overrideActive, true);
        const seeded = await page.evaluate(async ({ oldName, keepName }) => {
          const { DraftStore } = await import("/draft-store.mjs");
          const store = await DraftStore.open();
          const random = (count) => Array.from({ length: count }, () =>
            btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(32768))))).join("");
          try {
            await store.saveDraft(oldName, "base", { payload: random(12) }, 200);
            await store.saveDraft(keepName, "base", { payload: random(2) }, 300);
            return (await store.listDrafts()).length;
          } finally { store.close(); }
        }, { oldName, keepName });
        assert.equal(seeded, 3);
        const before = await cdp.send("Storage.getUsageAndQuota", { origin });
        console.log("FIXTURE_QUOTA_BEFORE_RESCUE", before.usage, before.quota);
        const result = await page.evaluate(async ({ latestName }) => {
          const { DraftStore, showDraftQuotaNotice } = await import("/draft-store.mjs");
          const events = [];
          const store = await DraftStore.open({ onQuotaEviction: (names, saved) => {
            events.push({ names, saved });
            showDraftQuotaNotice(document, names.length, saved);
          } });
          const random = (count) => Array.from({ length: count }, () =>
            btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(32768))))).join("");
          try {
            const saved = await store.saveDraft(latestName, "base", { payload: random(12) }, 400);
            const notice = document.querySelector("[data-id-draft-quota-notice]");
            return { events, names: (await store.listDrafts()).map(d => d.name).sort(),
              saved: saved.updatedAt, notice: notice?.textContent, role: notice?.getAttribute("role"),
              live: notice?.getAttribute("aria-live") };
          } finally { store.close(); }
        }, { latestName });
        assert.deepEqual(result, {
          events: [{ names: [expected.name, oldName], saved: true }],
          names: [keepName, latestName].sort(), saved: 400,
          notice: "This browser removed 2 older local drafts. Your latest draft was saved on this device.",
          role: "status", live: "polite",
        });
      } finally {
        await cdp.send("Storage.overrideQuotaForOrigin", { origin });
        await cdp.detach();
      }
    });
    await useProfile(async (page) => {
      const result = await page.evaluate(async ({ latestName, keepName }) => {
        const { DraftStore } = await import("/draft-store.mjs");
        const store = await DraftStore.open();
        try {
          const latest = await store.loadDraft(latestName);
          const keep = await store.loadDraft(keepName);
          return { names: (await store.listDrafts()).map(d => d.name).sort(),
            latestAt: latest?.updatedAt, keepAt: keep?.updatedAt };
        } finally { store.close(); }
      }, { latestName, keepName });
      assert.deepEqual(result, { names: [keepName, latestName].sort(), latestAt: 400, keepAt: 300 });
    });
    console.log("ID_EDITOR_DRAFT_REAL_QUOTA_EVICTION_OK");
    // Oversized replacement remains impossible even after the last older
    // draft is removed. The same-name last good draft must survive.
    let retainedDigest;
    await useProfile(async (page) => {
      const cdp = await page.context().newCDPSession(page);
      await cdp.send("Storage.overrideQuotaForOrigin", { origin, quotaSize: 2 * 1024 * 1024 });
      try {
        const quota = await cdp.send("Storage.getUsageAndQuota", { origin });
        assert.equal(quota.overrideActive, true);
        // A deletion includes the store's atomic operation metadata. Leave
        // room for that transaction, but not the oversized replacement.
        assert.ok(quota.usage < quota.quota, "existing profile must fit before replacement");
        console.log("FIXTURE_QUOTA_BEFORE_REFUSAL", quota.usage, quota.quota);
        const result = await page.evaluate(async ({ latestName }) => {
          const { DraftStore, showDraftQuotaNotice } = await import("/draft-store.mjs");
          const events = [];
          const store = await DraftStore.open({ onQuotaEviction: (names, saved) => {
            events.push({ names, saved });
            showDraftQuotaNotice(document, names.length, saved);
          } });
          const old = await store.loadDraft(latestName);
          const payload = Array.from({ length: 96 }, () =>
            btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(32768))))).join("");
          try {
            let errorName;
            try {
              await store.saveDraft(latestName, "replacement-base", { payload }, 500);
            } catch (error) { errorName = error.name; }
            const retained = await store.loadDraft(latestName);
            const digest = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256",
              new TextEncoder().encode(JSON.stringify(retained))))).map(b=>b.toString(16).padStart(2,"0")).join("");
            const notice = document.querySelector("[data-id-draft-quota-notice]");
            return { errorName, events, names: (await store.listDrafts()).map(d=>d.name),
              unchanged: JSON.stringify(old) === JSON.stringify(retained), digest,
              notice: notice?.textContent, role: notice?.getAttribute("role"), live: notice?.getAttribute("aria-live") };
          } finally { store.close(); }
        }, { latestName });
        retainedDigest = result.digest;
        assert.match(retainedDigest, /^[a-f0-9]{64}$/);
        assert.deepEqual(result, { errorName: "QuotaExceededError", events: [{names:[keepName],saved:false}],
          names:[latestName], unchanged:true, digest:retainedDigest,
          notice:"This browser removed 1 older local draft. Your latest draft could not be saved on this device.",
          role:"status", live:"polite" });
      } finally {
        await cdp.send("Storage.overrideQuotaForOrigin", { origin });
        await cdp.detach();
      }
    });
    await useProfile(async (page) => {
      const result = await page.evaluate(async ({ latestName }) => {
        const { DraftStore } = await import("/draft-store.mjs");
        const store = await DraftStore.open();
        try {
          const retained = await store.loadDraft(latestName);
          const digest = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256",
            new TextEncoder().encode(JSON.stringify(retained))))).map(b=>b.toString(16).padStart(2,"0")).join("");
          return { names:(await store.listDrafts()).map(d=>d.name), updatedAt:retained?.updatedAt, digest };
        } finally { store.close(); }
      }, { latestName });
      assert.deepEqual(result, {names:[latestName],updatedAt:400,digest:retainedDigest});
    });
    console.log("ID_EDITOR_DRAFT_QUOTA_REPLACEMENT_REFUSED_OK");
  }

  if (process.argv[3] === "--persistence-notice") {
    // The fixture's real local draft is present, but never server-synced.
    await useProfile(async (page) => {
      const result = await page.evaluate(async (record) => {
        const { DraftStore, DraftPersistenceNotice } = await import("/draft-store.mjs");
        const store = await DraftStore.open();
        const status = new DraftPersistenceNotice(document);
        try {
          const attempt = status.begin();
          const saved = await store.saveDraft(record.name, record.baseHash, record.doc, record.updatedAt);
          status.settle(attempt, true);
          const notice = document.querySelector("[data-id-draft-persistence-notice]");
          const localMessage = notice?.textContent;
          const role = notice?.getAttribute("role");
          const live = notice?.getAttribute("aria-live");
          const newer = status.begin();
          status.settle(newer, false);
          status.clear(attempt);
          status.settle(attempt, true);
          const failureMessage = notice?.textContent;
          status.clear(newer);
          status.settle(newer, false);
          return { saved, localMessage, role, live, failureMessage,
            cleared: document.querySelector("[data-id-draft-persistence-notice]") === null };
        } finally { store.close(); }
      }, expected);
      assert.deepEqual(result, { saved: expected,
        localMessage:"A local draft was saved in this browser, not synced to the server. Clearing site data can remove it.",
        role:"status", live:"polite",
        failureMessage:"The latest draft could not be saved locally or synced. Keep this editor open and retry saving or export your changes.",
        cleared:true });
    });
    // Real site data clearing on the disposable loopback origin only.
    await useProfile(async (page) => {
      const cdp = await page.context().newCDPSession(page);
      try { await cdp.send("Storage.clearDataForOrigin", { origin, storageTypes:"all" }); }
      finally { await cdp.detach(); }
    });
    await useProfile(async (page) => {
      const result = await page.evaluate(async (record) => {
        const { DraftStore, DraftPersistenceNotice, draftSyncDecision } = await import("/draft-store.mjs");
        const status = new DraftPersistenceNotice(document);
        const store = await DraftStore.open();
        try {
          const draft = await store.loadDraft(record.name);
          status.clear();
          return { draft, decision:draftSyncDecision(draft,record.baseHash),
            notice:document.querySelector("[data-id-draft-persistence-notice]") !== null };
        } finally { store.close(); }
      }, expected);
      assert.deepEqual(result, { draft:null, decision:"none", notice:false });
    });
    console.log("ID_EDITOR_DRAFT_LOCAL_ONLY_NOTICE_OK");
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
