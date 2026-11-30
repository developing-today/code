import { spawn, type ChildProcess } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test, expect, type Page } from "@playwright/test";

/**
 * Offline drafts E2E (#14774 slice 4, design #13918 §7).
 *
 * The store-layer half of slice 4 landed with #16808: when a save
 * fails, the editor persists the edited doc as a draft in IndexedDB
 * (web/src/draft-store.ts, `drafts` namespace of the `id-web`
 * database, through the pkgs/id/browser request-batch adapter), and
 * at editor open the store layer syncs the draft through the normal
 * /api/save path when its base version is still current. The service
 * worker stays a cache throughout — it never sees a draft.
 *
 * This spec proves that contract in a real browser, against a server
 * of its own that it stops and restarts (the slice-2 pattern: a real
 * network failure, not Playwright's offline emulation, which does not
 * reach every fetch the page makes):
 * - online: create a file and open it in the editor;
 * - server stopped: an edit's save fails, and the edited doc appears
 *   as a draft record in IndexedDB instead of being lost;
 * - server back: reopening the editor syncs the draft — the record
 *   is cleared, and a fresh browser context (no local draft) sees
 *   the offline edit served from the server.
 *
 * Oracle: the draft record in IndexedDB (present with the offline
 * edit and the creation base hash while the server is down, absent
 * after reopen) plus the fresh context's rendered content. Nothing
 * else is accepted as proof of the sync.
 *
 * Prerequisites:
 * - Web variant must be built first (`just build`)
 * - The spec starts its own server from the local build, so it skips
 *   where no local binary exists (the NixOS VM mode).
 */

const DRAFT_DB = "id-web";
const DRAFT_NAMESPACE = "drafts";

// The spec's own server, on a port of its own (the config uses
// TEST_PORT and TEST_PORT + 1; slice 2's spec uses TEST_PORT + 7).
const ID_BIN = resolve(process.env.ID_E2E_BIN ?? "../target/debug/id");
const OWN_PORT = (Number(process.env.TEST_PORT) || 4173) + 11;
const OWN_ORIGIN = `http://localhost:${OWN_PORT}`;
const SANDBOX_FLAGS = process.env.NIX_BUILD_TOP ? ["--no-mdns", "--no-relay", "--no-gossip"] : [];

/**
 * A disposable `id serve --web` the spec can stop and restart.
 *
 * Deliberately NOT `--ephemeral`: that flag is in-memory storage
 * ("content is lost when the server stops"), so a restarted server
 * would resolve no file by name and this spec's reopen leg could
 * never work. With `--data-dir` (which also sets the process cwd)
 * the persistent store at `<dir>/.iroh-store` keeps the created
 * file's blob and name tag alive across the restart (#17070).
 */
class OwnServer {
  private child: ChildProcess | null = null;
  private readonly dir = mkdtempSync(join(tmpdir(), "id-e2e-drafts-"));

  async start(): Promise<void> {
    // --data-dir isolates this server's key, event store and serve
    // lock in its own directory (the config's servers do the same,
    // #15145), and the same directory across restarts keeps the
    // created file alive for the sync leg.
    const child = spawn(
      ID_BIN,
      ["--data-dir", this.dir, "serve", "--web", "--port", String(OWN_PORT), ...SANDBOX_FLAGS],
      { cwd: this.dir, stdio: ["ignore", "inherit", "inherit"] },
    );
    this.child = child;
    const deadline = Date.now() + 60_000;
    while (Date.now() < deadline) {
      if (child.exitCode !== null) throw new Error(`id serve exited early with ${child.exitCode}`);
      if (await reachable(`${OWN_ORIGIN}/files`)) return;
      await new Promise((r) => setTimeout(r, 250));
    }
    throw new Error(`id serve did not answer on ${OWN_ORIGIN} within 60s`);
  }

  async dumpStore(tag: string, fname: string): Promise<void> {
    try {
      const fs = await import("node:fs");
      const path = await import("node:path");
      const storeDir = path.join(this.dir, ".iroh-store");
      const listing: string[] = [];
      const walk = (d: string, prefix: string): void => {
        for (const e of fs.readdirSync(d, { withFileTypes: true })) {
          const p = path.join(d, e.name);
          if (e.isDirectory()) walk(p, `${prefix}${e.name}/`);
          else listing.push(`${prefix}${e.name}:${fs.statSync(p).size}`);
        }
      };
      walk(storeDir, "");
      const db = fs.readFileSync(path.join(storeDir, "blobs.db"));
      console.log(`[probe] store dump (${tag}):`, listing.join(" "), "blobs.db has-name=", db.includes(Buffer.from(fname)));
    } catch (err) {
      console.log("[probe] store dump failed:", String(err));
    }
  }

  async stop(): Promise<void> {
    const child = this.child;
    this.child = null;
    if (!child || child.exitCode !== null) return;
    const exited = new Promise<void>((r) => child.once("exit", () => r()));
    child.kill("SIGTERM");
    const killer = setTimeout(() => child.kill("SIGKILL"), 10_000);
    await exited;
    clearTimeout(killer);
    // The port must refuse connections before the spec relies on it.
    await expect.poll(() => reachable(`${OWN_ORIGIN}/`), { timeout: 10_000 }).toBe(false);
  }

  async dispose(): Promise<void> {
    await this.stop();
    rmSync(this.dir, { recursive: true, force: true });
  }
}

async function reachable(url: string): Promise<boolean> {
  try {
    const response = await fetch(url, { signal: AbortSignal.timeout(2_000) });
    return response.ok;
  } catch {
    return false;
  }
}

/** Create a file with initial content via the API (autosave.spec pattern). */
async function createFile(page: Page, name: string): Promise<string> {
  const createResp = await page.request.post(`${OWN_ORIGIN}/api/new`, { data: { name } });
  expect(createResp.ok()).toBeTruthy();
  const { hash } = (await createResp.json()) as { hash: string; name: string };

  const saveResp = await page.request.post(`${OWN_ORIGIN}/api/save`, {
    data: {
      doc_id: hash,
      name,
      doc: {
        type: "doc",
        content: [{ type: "code_block", content: [{ type: "text", text: `draft-base-${name}` }] }],
      },
    },
  });
  expect(saveResp.ok()).toBeTruthy();
  const saved = (await saveResp.json()) as { hash: string };
  return saved.hash;
}

async function openEditor(page: Page, name: string): Promise<void> {
  await page.goto(`${OWN_ORIGIN}/edit/${encodeURIComponent(name)}`);
  await expect(page.locator("#editor-container")).toBeVisible({ timeout: 10_000 });
  await expect(page.locator("#save-btn")).toBeEnabled({ timeout: 10_000 });
  await expect(page.locator(".ProseMirror")).toBeVisible({ timeout: 10_000 });
}

/** Read the raw draft record for `name` from IndexedDB, or null. */
async function readDraft(page: Page, name: string): Promise<string | null> {
  return page.evaluate(
    async ({ dbName, namespace, key }) => {
      const db = await new Promise<IDBDatabase>((resolveDb, rejectDb) => {
        const open = indexedDB.open(dbName);
        open.onsuccess = () => resolveDb(open.result);
        open.onerror = () => rejectDb(open.error);
      });
      try {
        if (!db.objectStoreNames.contains(namespace)) return null;
        return await new Promise<string | null>((resolveGet, rejectGet) => {
          const request = db.transaction(namespace, "readonly").objectStore(namespace).get(key);
          request.onsuccess = () => resolveGet((request.result as string | undefined) ?? null);
          request.onerror = () => rejectGet(request.error);
        });
      } finally {
        db.close();
      }
    },
    { dbName: DRAFT_DB, namespace: DRAFT_NAMESPACE, key: name },
  );
}

test.describe("Offline drafts", () => {
  test("a draft written while the server is down syncs on reopen", async ({ page, browser }) => {
    test.setTimeout(180_000);
    page.on("console", (msg) => console.log("[browser]", msg.type(), msg.text()));
    page.on("pageerror", (err) => console.log("[pageerror]", String(err)));
    test.skip(!existsSync(ID_BIN), `no local id binary at ${ID_BIN} (remote-server mode)`);
    const server = new OwnServer();
    const filename = `offline-draft-${Date.now()}.txt`;
    const marker = `offline-edit-${Date.now()}`;
    try {
      await server.start();
      const baseHash = await createFile(page, filename);
      const apiFiles = await page.request.get(`${OWN_ORIGIN}/api/files`);
      const apiFilesBody = await apiFiles.text();
      console.log("[probe] /api/files status=", apiFiles.status(), "len=", apiFilesBody.length, "has-name=", apiFilesBody.includes(filename), "has-baseHash=", apiFilesBody.includes(baseHash));
      const tagsResp = await page.request.get(`${OWN_ORIGIN}/api/tags`);
      console.log("[probe] /api/tags status=", tagsResp.status(), "body=", (await tagsResp.text()).slice(0, 400));
      const filesResp = await page.request.get(`${OWN_ORIGIN}/files`);
      console.log("[probe] /files status=", filesResp.status(), "has-name=", (await filesResp.text()).includes(filename));
      const nf = await createFile(page, `probe2-${Date.now()}.txt`);
      console.log("[probe] created fresh file in process 2, hash=", nf);
      const files2 = await page.request.get(`${OWN_ORIGIN}/files`);
      console.log("[probe] /files after fresh create has-probe2=", (await files2.text()).includes("probe2-"));
      await openEditor(page, filename);

      // The network to the server is gone: the next save cannot reach
      // /api/save, so the store layer must keep the edit as a draft.
      await server.stop();
      await server.dumpStore("after-stop-1", filename);

      await page.locator(".ProseMirror").click();
      await page.keyboard.press("End");
      await page.keyboard.type(` ${marker}`);
      // Force the save now rather than waiting out the autosave
      // debounce; either path persists the draft on failure.
      await page.locator("#save-btn").click();

      await expect
        .poll(
          async () => {
            const raw = await readDraft(page, filename);
            if (raw === null) return false;
            const record = JSON.parse(raw) as { name: string; baseHash: string; doc: unknown };
            return record.name === filename && record.baseHash === baseHash && JSON.stringify(record.doc).includes(marker);
          },
          { timeout: 20_000 },
        )
        .toBe(true);

      // Back online: reopening the editor syncs the draft through the
      // store layer and clears the local record.
      await server.start();
      await server.dumpStore("after-start-2", filename);
      for (let i = 0; i < 15; i++) {
        const resp = await page.request.get(`${OWN_ORIGIN}/edit/${encodeURIComponent(filename)}`);
        const html = await resp.text();
        const m = html.match(/data-doc-id="([^"]*)"/);
        console.log(`[probe] attempt ${i} status=${resp.status()} docId=${m ? m[1] : "?"}`);
        if (m && m[1]) break;
        await page.waitForTimeout(2_000);
      }
      await page.goto(`${OWN_ORIGIN}/edit/${encodeURIComponent(filename)}`);
      await page.waitForTimeout(12_000);
      const dump = await page.evaluate(() => ({
        editorStatus: document.getElementById("editor-status")?.textContent ?? null,
        saveDisabled: (document.getElementById("save-btn") as HTMLButtonElement | null)?.disabled ?? null,
        proseMirror: document.querySelector(".ProseMirror") !== null,
        docId: document.getElementById("editor-container")?.dataset.docId ?? null,
        hash: document.getElementById("editor-container")?.dataset.hash ?? null,
        editorText: document.getElementById("editor")?.textContent?.slice(0, 120) ?? null,
      }));
      console.log("[dump]", JSON.stringify(dump));
      await openEditor(page, filename);
      await expect.poll(() => readDraft(page, filename), { timeout: 20_000 }).toBeNull();

      // A fresh context holds no draft and no local editor state, so
      // the marker it renders came from the server: the sync landed.
      const fresh = await browser.newContext();
      try {
        const freshPage = await fresh.newPage();
        await openEditor(freshPage, filename);
        await expect(freshPage.locator(".ProseMirror")).toContainText(marker, { timeout: 10_000 });
      } finally {
        await fresh.close();
      }
    } finally {
      await server.dispose();
    }
  });
});
