import { fileURLToPath } from "node:url";
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { expect, test, type Page } from "@playwright/test";

// The challenge panel has its own live region. Require the notebook's status role.
function notebookStatus(page: Page) {
  return page.getByRole("status").and(page.locator("#status"));
}

const app = new URL("../../apps/atlas-notes/web/", import.meta.url);
const fixture = "http://atlas-notes.test";
const source = { source_id: "note-a", revision_id: "rev-2" };
const hit = {
  source,
  provenance_id: "publication-a",
  matched_terms: ["orchard"],
  score: 1,
  reader_id: "reader",
  policy_epoch: 1,
  generation: "g1",
  permitted_links: [
    {
      edge_id: "edge-b",
      provenance_id: "publication-edge-b",
      target: { source_id: "note-b", revision_id: "rev-1" },
    },
  ],
};

async function fixtureAssets(page: Page) {
  await page.route(fixture + "/atlas-notes", (route) =>
    route.fulfill({
      contentType: "text/html",
      path: fileURLToPath(new URL("index.html", app)),
    }),
  );
  await page.route(fixture + "/atlas-notes/ui.js", (route) =>
    route.fulfill({
      contentType: "text/javascript",
      path: fileURLToPath(new URL("ui.js", app)),
    }),
  );
}

async function fixtureSession(page: Page) {
  await page.route(fixture + "/api/atlas-notes/session", async (route) => {
    await route.fulfill({ json: { session: "fixture-session" } });
  });
}

async function search(page: Page, query: string) {
  const input = page.getByRole("searchbox", { name: "Words from the note" });
  await input.fill(query);
  await input.press("Enter");
}

async function inspectFirst(page: Page) {
  const first = page.locator("summary").first();
  await expect(first).toBeFocused();
  await first.press("Enter");
  await first.press("Tab");
  await expect(page.getByRole("button", { name: "Open exact revision" }).first()).toBeFocused();
}

type RevocationService = { child: ChildProcess; url: string; port: number };

async function startRevocationService(
  statePath: string,
  port = 0,
  script = process.env.ATLAS_NOTES_SERVICE_SCRIPT,
  authored = false,
): Promise<RevocationService> {
  const atlas = process.env.ATLAS_NOTES_SESSION_ATLAS;
  const access = process.env.ID_ATLAS_NOTES_ACCESS;
  const contract = process.env.ID_ATLAS_NOTES_CONTRACT;
  if (!script || !access || !contract) throw new Error("Atlas Notes revocation host paths are missing");
  const child = spawn(
    "python3",
    [
      "-I",
      script,
      "--port",
      String(port),
      "--access-binary",
      access,
      authored ? "--notebook" : "--state",
      statePath,
      ...(atlas ? ["--session-atlas-binary", atlas] : []),
    ],
    {
      env: { ...process.env, ID_ATLAS_NOTES_CONTRACT: contract },
      stdio: ["ignore", "pipe", "pipe"],
    },
  );
  const stdout = child.stdout;
  const stderr = child.stderr;
  if (!stdout || !stderr) {
    child.kill("SIGTERM");
    throw new Error("Atlas Notes service pipes were not created");
  }
  let output = "";
  let errors = "";
  stdout.setEncoding("utf8");
  stderr.setEncoding("utf8");
  stderr.on("data", (chunk: string) => {
    errors += chunk;
  });
  return await new Promise<RevocationService>((resolve, reject) => {
    const timeout = setTimeout(() => {
      child.kill("SIGTERM");
      reject(new Error(`Atlas Notes did not start: ${errors}`));
    }, 20_000);
    child.once("error", (error) => {
      clearTimeout(timeout);
      reject(error);
    });
    child.once("exit", (code) => {
      clearTimeout(timeout);
      reject(new Error(`Atlas Notes exited before ready (${code}): ${errors}`));
    });
    stdout.on("data", (chunk: string) => {
      output += chunk;
      const match = output.match(/http:\/\/127\.0\.0\.1:(\d+)\/atlas-notes/);
      if (!match) return;
      clearTimeout(timeout);
      const actualPort = Number(match[1]);
      resolve({ child, url: `http://127.0.0.1:${actualPort}`, port: actualPort });
    });
  });
}

async function stopRevocationService(service: RevocationService) {
  if (service.child.exitCode !== null) return;
  await new Promise<void>((resolve) => {
    const timeout = setTimeout(() => {
      service.child.kill("SIGKILL");
      resolve();
    }, 10_000);
    timeout.unref();
    service.child.once("exit", () => {
      clearTimeout(timeout);
      resolve();
    });
    service.child.kill("SIGTERM");
  });
}

test("browser fixture: inspect with keys, open exact revision, then refuse a stale open", async ({ page }) => {
  await fixtureAssets(page);
  await fixtureSession(page);
  let opens = 0;
  await page.route(fixture + "/api/atlas-notes/search", async (route) => {
    expect(route.request().method()).toBe("POST");
    expect(route.request().postDataJSON()).toEqual({ query: "orchard", session: "fixture-session" });
    await route.fulfill({
      json: {
        token: "view-receipt",
        response: {
          reader_id: "reader",
          policy_epoch: 1,
          generation: "g1",
          status: { kind: "ready" },
          hits: [hit],
        },
      },
    });
  });
  await page.route(fixture + "/api/atlas-notes/open", async (route) => {
    expect(route.request().postDataJSON()).toEqual({ token: "view-receipt", index: 0, session: "fixture-session" });
    opens++;
    if (opens === 1) {
      await route.fulfill({ json: { source, provenance_id: "publication-a", text: "<b>orchard</b>" } });
    } else {
      await route.fulfill({ status: 409 });
    }
  });
  await page.goto(fixture + "/atlas-notes");
  await search(page, "orchard");
  await inspectFirst(page);
  await expect(page.locator("summary")).toHaveText("note-a · rev-2");
  await expect(page.locator("details").first().getByText("Matched terms: orchard")).toBeVisible();
  await expect(page.getByRole("heading", { name: "Permitted one-hop links" })).toBeVisible();
  await expect(page.locator("details ul")).toContainText("edge-b");
  await page.keyboard.press("Enter");
  await expect(page.locator("#text")).toHaveText("<b>orchard</b>");
  await expect(page.locator("#text b")).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "Opened revision" })).toBeFocused();
  await page.getByRole("button", { name: "Open exact revision" }).focus();
  await page.keyboard.press("Enter");
  await expect(notebookStatus(page)).toContainText("Search again");
  await expect(page.locator("#text")).toBeEmpty();
  await expect(page.locator("summary")).toHaveCount(0);
});

test("browser fixture: empty results and unavailable retrieval are distinguishable", async ({ page }) => {
  await fixtureAssets(page);
  await fixtureSession(page);
  await page.route(fixture + "/api/atlas-notes/search", async (route) => {
    const { query } = route.request().postDataJSON();
    const status = query === "empty" ? { kind: "ready" } : { kind: "unavailable", reason: "offline" };
    await route.fulfill({ json: { token: "", response: { status, hits: [] } } });
  });
  await page.goto(fixture + "/atlas-notes");
  await search(page, "empty");
  await expect(notebookStatus(page)).toHaveText("No matching notes.");
  await search(page, "offline");
  await expect(notebookStatus(page)).toHaveText("Search unavailable: offline");
  await expect(page.locator("summary")).toHaveCount(0);
});

test("normal app host: find, inspect and open the exact permitted notebook revision", async ({ page }) => {
  const base = process.env.ATLAS_NOTES_BASE_URL;
  test.skip(!base, "Run against serve.py with ATLAS_NOTES_BASE_URL to exercise the actual host");
  await page.goto(new URL("/atlas-notes", base).href);
  await page.getByRole("button", { name: "Create Reader A sample notes" }).click();
  await expect(notebookStatus(page)).toContainText("note-a@r2 and note-b@r1");
  await page.getByRole("button", { name: "Grant note-a@r2 to Reader B" }).click();
  await expect(notebookStatus(page)).toContainText("Granted Reader B access");
  await search(page, "orchard");
  await inspectFirst(page);
  await expect(page.locator("summary")).toHaveText(["note-a · r2", "note-b · r1"]);
  await expect(page.locator("details").first().locator("ul li")).toHaveText(["note-b · r1 · a-to-b · pub-edge-ab"]);
  await expect(page.locator("details").first().getByText("Matched terms: orchard")).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(page.locator("#identity")).toHaveText("note-a · r2");
  await expect(page.locator("#provenance")).toHaveText("Provenance: pub-a2");
  await expect(page.locator("#text")).toHaveText("The orchard ledger records spring grafts.");
  console.log(
    "Browser transcript: /atlas-notes → orchard → inspect note-a · r2 → open pub-a2 → The orchard ledger records spring grafts.",
  );
  await search(page, "quasarzz");
  await expect(notebookStatus(page)).toHaveText("No matching notes.");
  await expect(page.locator("#text")).toBeEmpty();
  await page.getByLabel("ID session").selectOption("reader-b");
  await search(page, "orchard");
  await expect(page.locator("summary")).toHaveText(["note-a · r2"]);
  await inspectFirst(page);
  await page.keyboard.press("Enter");
  await expect(page.locator("#identity")).toHaveText("note-a · r2");
  await expect(page.locator("#text")).toHaveText("The orchard ledger records spring grafts.");
});

test("browser receipt: grant revocation denies stale receipts and persists across restart", async ({ browser }) => {
  const receiptPath = process.env.ATLAS_NOTES_BROWSER_RECEIPT;
  test.skip(
    !receiptPath ||
      !process.env.ATLAS_NOTES_SERVICE_SCRIPT ||
      !process.env.ID_ATLAS_NOTES_ACCESS ||
      !process.env.ID_ATLAS_NOTES_CONTRACT,
    "Run verify_hosts.sh to record the browser revocation receipt",
  );
  const work = mkdtempSync(join(tmpdir(), "atlas-notes-browser-revocation-"));
  const statePath = join(work, "grants.json");
  let service = await startRevocationService(statePath);
  try {
    const owner = await browser.newPage();
    const reader = await browser.newPage();
    await owner.goto(new URL("/atlas-notes", service.url).href);
    await reader.goto(new URL("/atlas-notes", service.url).href);
    await expect(notebookStatus(owner)).toContainText("Reader A ID session active");
    await expect(notebookStatus(reader)).toContainText("Reader A ID session active");
    await reader.getByLabel("ID session").selectOption("reader-b");
    await expect(notebookStatus(reader)).toContainText("Reader B session active");

    await owner.getByRole("button", { name: "Create Reader A sample notes" }).click();
    await expect(notebookStatus(owner)).toContainText("note-a@r2 and note-b@r1");
    await search(reader, "orchard");
    await expect(notebookStatus(reader)).toHaveText("No matching notes.");
    await owner.getByRole("button", { name: "Grant note-a@r2 to Reader B" }).click();
    await expect(notebookStatus(owner)).toContainText("Granted Reader B access");

    const searchbox = reader.getByRole("searchbox", { name: "Words from the note" });
    await expect(searchbox).toHaveAccessibleName("Words from the note");
    let openRequests = 0;
    reader.on("request", (request) => {
      if (request.method() === "POST" && new URL(request.url()).pathname === "/api/atlas-notes/open") {
        openRequests++;
      }
    });
    await search(reader, "orchard");
    const result = reader.locator("summary");
    await expect(result).toHaveText(["note-a · r2"]);
    await expect(result).toBeFocused();
    const resultsTree = await result.ariaSnapshot();
    expect(resultsTree).toContain("note-a · r2");
    expect(await reader.locator("body").ariaSnapshot()).not.toContain("note-b");
    await inspectFirst(reader);
    const openButton = reader.getByRole("button", { name: "Open exact revision" });
    await expect(openButton).toHaveAccessibleName("Open exact revision");
    await expect(openButton).toBeFocused();
    await reader.keyboard.press("Enter");
    await expect(notebookStatus(reader)).toHaveText("Revision opened.");
    const heading = reader.getByRole("heading", { name: "Opened revision" });
    await expect(heading).toBeFocused();
    expect(openRequests).toBe(1);
    await expect(reader.locator("#identity")).toHaveText("note-a · r2");
    await expect(reader.locator("#provenance")).toHaveText("Provenance: pub-a2");
    await expect(reader.locator("#text")).toHaveText("The orchard ledger records spring grafts.");

    const downloadStarted = reader.waitForEvent("download");
    await reader.getByRole("button", { name: "Export revision as JSON" }).click();
    const download = await downloadStarted;
    expect(download.suggestedFilename()).toBe("atlas-note.json");
    const downloaded = join(work, "browser.json");
    await download.saveAs(downloaded);
    const terminal = spawnSync(process.env.ID_ATLAS_NOTES_CONTRACT!, ["text", "--port", String(service.port)], {
      cwd: work,
      encoding: "utf8",
      timeout: 15000,
      input: "reader b\nsearch orchard\nexport 1 terminal.json\nexport 1 terminal.json\nquit\n",
    });
    expect(terminal.status, terminal.stderr).toBe(0);
    expect(terminal.stdout).toContain("Exported: note-a @ r2");
    expect(terminal.stdout).toContain("Could not save export:");
    const exported = readFileSync(downloaded);
    expect(exported.equals(readFileSync(join(work, "terminal.json")))).toBe(true);
    expect(JSON.parse(exported.toString("utf8"))).toEqual({
      format: "id.atlas-note.v1",
      source: { source_id: "note-a", revision_id: "r2" },
      provenance_id: "pub-a2",
      text: "The orchard ledger records spring grafts.",
    });
    console.log("Browser download and terminal export match exactly for pub-a2.");

    await owner.getByRole("button", { name: "Revoke Reader B grant" }).click();
    await expect(notebookStatus(owner)).toContainText("Revoked Reader B's note-a@r2 grant");
    const staleExport = reader.waitForResponse((response) => response.url().endsWith("/export"));
    await reader.getByRole("button", { name: "Export revision as JSON" }).click();
    expect((await staleExport).status()).toBe(409);
    await expect(notebookStatus(reader)).toHaveText("Export refused. Search again to check current access.");
    const staleOpen = reader.waitForResponse((response) => response.url().endsWith("/open"));
    await openButton.focus();
    await reader.keyboard.press("Enter");
    expect((await staleOpen).status()).toBe(409);
    await expect(notebookStatus(reader)).toContainText("Search again");
    await expect(reader.locator("#text")).toBeEmpty();
    const deniedTree = await reader.locator("body").ariaSnapshot();
    expect(deniedTree).not.toContain("The orchard ledger records spring grafts.");
    expect(deniedTree).not.toContain("note-b");
    expect(openRequests).toBe(2);
    await search(reader, "orchard");
    await expect(notebookStatus(reader)).toHaveText("No matching notes.");

    const port = service.port;
    await stopRevocationService(service);
    service = await startRevocationService(statePath, port);
    await owner.reload();
    await expect(notebookStatus(owner)).toContainText("Reader A ID session active");
    await owner.getByRole("button", { name: "Create Reader A sample notes" }).click();
    await expect(notebookStatus(owner)).toContainText("note-a@r2 and note-b@r1");
    await search(owner, "orchard");
    await expect(owner.locator("summary")).toHaveText(["note-a · r2", "note-b · r1"]);

    await reader.reload();
    await expect(notebookStatus(reader)).toContainText("Reader A ID session active");
    await reader.getByLabel("ID session").selectOption("reader-b");
    await expect(notebookStatus(reader)).toContainText("Reader B session active");
    await search(reader, "orchard");
    await expect(notebookStatus(reader)).toHaveText("No matching notes.");

    mkdirSync(dirname(receiptPath!), { recursive: true });
    writeFileSync(
      receiptPath!,
      JSON.stringify(
        {
          host: "browser",
          pre_grant_search: [],
          grant: "Reader A granted Reader B read access to note-a@r2",
          pre_revoke_search: ["note-a@r2"],
          pre_revoke_open: "allowed",
          revoke: "Reader A revoked Reader B grant through current ID session",
          stale_receipt_open_http_status: 409,
          accessibility_baseline: {
            evidence: "Chromium accessibility tree and keyboard, not physical assistive devices",
            search: { role: "searchbox", name: "Words from the note" },
            focused_result_tree: resultsTree,
            open: { role: "button", name: "Open exact revision", requests_per_activation: 1 },
            focus_after_open: { role: "heading", name: "Opened revision" },
            confirmed_provenance: "pub-a2",
            revoked_excerpt_in_accessibility_tree: false,
            unshared_revision_in_accessibility_tree: false,
          },
          post_revoke_search: [],
          restart: "same persistent GrantSet state file",
          reader_a_after_restart: ["note-a@r2", "note-b@r1"],
          reader_b_after_restart: [],
          oracle: "revoked note-a@r2 and unshared note-b@r1 remain invisible to Reader B",
        },
        null,
        2,
      ) + "\n",
    );
    console.log(
      "Browser receipt: grant, search, open, revoke, stale denial, restart denial; note-b@r1 remained hidden from Reader B.",
    );
    await owner.close();
    await reader.close();
  } finally {
    await stopRevocationService(service);
    rmSync(work, { recursive: true, force: true });
  }
});

test("identical Unicode text keeps each permitted publication in both hosts", async ({ page }) => {
  const script = process.env.ATLAS_NOTES_DUPLICATE_SCRIPT;
  test.skip(!script, "Run verify_hosts.sh for the duplicate publication fixture");
  const work = mkdtempSync(join(tmpdir(), "id-notes-copies-"));
  const state = join(work, "grants.json");
  let service = await startRevocationService(state, 0, script);
  const terminal = (input: string) => {
    const result = spawnSync(process.env.ID_ATLAS_NOTES_CONTRACT!, ["text", "--port", String(service.port)], {
      cwd: work,
      encoding: "utf8",
      timeout: 15000,
      input: input + "\nquit\n",
    });
    expect(result.status, result.stderr).toBe(0);
    return result.stdout;
  };
  try {
    const revisions = [
      { source_id: "note-a", revision_id: "r2", publication: "pub-a2" },
      { source_id: "note-b", revision_id: "r1", publication: "pub-b1" },
    ];
    await page.goto(new URL("/atlas-notes", service.url).href);
    await expect(notebookStatus(page)).toContainText("Reader A ID session active");
    expect(terminal("publish\ngrant")).toContain("Granted Reader B");
    await search(page, "orchard");
    await expect(page.locator("summary")).toHaveText(["note-a · r2", "note-b · r1"]);
    const output = terminal("search orchard\nopen 1\nexport 1 a.json\nopen 2\nexport 2 b.json");
    for (const [i, { source_id, revision_id, publication }] of revisions.entries()) {
      expect(output).toContain("Opened: " + source_id + " @ " + revision_id);
      const details = page.locator("details").nth(i);
      await details.locator("summary").click();
      await details.getByRole("button", { name: "Open exact revision" }).click();
      await expect(page.locator("#provenance")).toHaveText("Provenance: " + publication);
      await expect(page.locator("#text")).toHaveText("Orchard café — 東京");
      const pending = page.waitForEvent("download");
      await details.getByRole("button", { name: "Export revision as JSON" }).click();
      const path = join(work, "web-" + i + ".json");
      await (await pending).saveAs(path);
      const bytes = readFileSync(path);
      expect(bytes.equals(readFileSync(join(work, i === 0 ? "a.json" : "b.json")))).toBe(true);
      expect(JSON.parse(bytes.toString("utf8"))).toEqual({
        format: "id.atlas-note.v1",
        source: { source_id, revision_id },
        provenance_id: publication,
        text: "Orchard café — 東京",
      });
    }
    await page.getByLabel("ID session").selectOption("reader-b");
    await expect(notebookStatus(page)).toContainText("Reader B session active");
    await search(page, "orchard");
    await expect(page.locator("summary")).toHaveText(["note-a · r2"]);
    await inspectFirst(page);
    await expect(page.locator("details li")).toHaveCount(0);
    expect(terminal("revoke\ngrant")).toContain("Granted Reader B");
    for (const [name, action] of [
      ["Export revision as JSON", "export"],
      ["Open exact revision", "open"],
    ]) {
      const denied = page.waitForResponse((response) => response.url().endsWith("/" + action));
      await page.getByRole("button", { name }).click();
      expect((await denied).status()).toBe(409);
    }
    await stopRevocationService(service);
    service = await startRevocationService(state, 0, script);
    expect(terminal("publish\nreader b\nsearch orchard\nopen 1")).toContain("Opened: note-a @ r2");
    await page.goto(new URL("/atlas-notes", service.url).href);
    await expect(notebookStatus(page)).toContainText("Reader A ID session active");
    await page.getByLabel("ID session").selectOption("reader-b");
    await expect(notebookStatus(page)).toContainText("Reader B session active");
    await search(page, "orchard");
    await expect(page.locator("summary")).toHaveText(["note-a · r2"]);
  } finally {
    await stopRevocationService(service);
    rmSync(work, { recursive: true, force: true });
  }
});

test("author across both hosts, replace a shared revision and reopen the local notebook", async ({ page }) => {
  test.skip(!process.env.ATLAS_NOTES_SESSION_ATLAS, "Run verify_hosts.sh with Atlas FTS");
  const work = mkdtempSync(join(tmpdir(), "id-authored-notes-"));
  const snapshot = join(work, "notebook.json");
  const start = () => startRevocationService(snapshot, 0, undefined, true);
  let service = await start();
  const terminal = (input: string) => {
    const result = spawnSync(process.env.ID_ATLAS_NOTES_CONTRACT!, ["text", "--port", String(service.port)], {
      cwd: work,
      encoding: "utf8",
      timeout: 15000,
      input: input + "\nquit\n",
    });
    expect(result.status, result.stderr).toBe(0);
    return result.stdout;
  };
  const ready = async () => {
    await page.goto(new URL("/atlas-notes", service.url).href);
    await expect(notebookStatus(page)).toContainText("Write a note or search this local notebook.");
    await expect(page.getByRole("button", { name: "Create Reader A sample notes" })).toBeHidden();
  };
  const switchToReader = async () => {
    await page.getByLabel("ID session").selectOption("reader-b");
    await expect(notebookStatus(page)).toContainText("Reader B session active");
    await expect(page.getByRole("button", { name: "Publish revision" })).toBeHidden();
  };
  try {
    await ready();
    await page.getByLabel("New revision").fill("界".repeat(342));
    await page.getByRole("button", { name: "Publish revision" }).click();
    await expect(notebookStatus(page)).toContainText("at most 1,024 UTF-8 bytes");
    await page.getByLabel("New revision").fill("Lantern café — 東京");
    await page.getByRole("button", { name: "Publish revision" }).click();
    await expect(notebookStatus(page)).toContainText("Published note-a@r1");
    const owner = terminal("publish b Lantern owner only\nsearch lantern\nopen 1\nopen 2");
    expect(owner).toContain("Created note-b@r1");
    expect(owner).toContain("Lantern café — 東京");
    expect(owner).toContain("Lantern owner only");
    await page.getByRole("button", { name: "Grant current Note A to Reader B" }).click();
    await expect(notebookStatus(page)).toContainText("Granted Reader B access to note-a@r1");
    await switchToReader();
    await search(page, "lantern");
    await expect(page.locator("summary")).toHaveText(["note-a · r1"]);
    await inspectFirst(page);
    await page.getByRole("button", { name: "Open exact revision" }).click();
    await expect(page.locator("#text")).toHaveText("Lantern café — 東京");
    expect(terminal("publish a Lantern changed")).toContain("Created note-a@r2");
    const stale = page.waitForResponse((response) => response.url().endsWith("/open"));
    await page.getByRole("button", { name: "Open exact revision" }).click();
    expect((await stale).status()).toBe(409);
    await search(page, "lantern");
    await expect(notebookStatus(page)).toHaveText("No matching notes.");
    expect(terminal("grant")).toContain("Granted Reader B access to note-a@r2");
    await search(page, "lantern");
    await expect(page.locator("summary")).toHaveText(["note-a · r2"]);

    await stopRevocationService(service);
    service = await start();
    await ready();
    await search(page, "lantern");
    await expect(page.locator("summary")).toHaveCount(2);
    const reopened = terminal("reader b\nsearch lantern\nopen 1\nexport 1 reopened.json");
    expect(reopened).toContain("Lantern changed");
    expect(reopened).not.toContain("note-b @");
    expect(JSON.parse(readFileSync(join(work, "reopened.json"), "utf8"))).toEqual({
      format: "id.atlas-note.v1",
      source: { source_id: "note-a", revision_id: "r2" },
      provenance_id: "pub-local-note-a-r2",
      text: "Lantern changed",
    });
    await page.getByRole("button", { name: "Revoke Reader B grant" }).click();
    await expect(notebookStatus(page)).toContainText("Revoked Reader B's note-a@r2");
    expect(terminal("reader b\nsearch lantern")).toContain("No matches.");
    await stopRevocationService(service);
    service = await start();
    await ready();
    await switchToReader();
    await search(page, "lantern");
    await expect(notebookStatus(page)).toHaveText("No matching notes.");
    console.log("PASS two authored notes, replacement, regrant, reopen and persisted revocation");
  } finally {
    await stopRevocationService(service);
    rmSync(work, { recursive: true, force: true });
  }
});

test("reader-scoped quote round trips between the browser and terminal", async ({ page }) => {
  test.skip(!process.env.ATLAS_NOTES_SESSION_ATLAS, "Run verify_hosts.sh with Atlas FTS");
  const work = mkdtempSync(join(tmpdir(), "id-citations-"));
  const service = await startRevocationService(join(work, "notebook.json"), 0, undefined, true);
  const terminal = (input: string) => {
    const result = spawnSync(process.env.ID_ATLAS_NOTES_CONTRACT!, ["text", "--port", String(service.port)], {
      cwd: work,
      encoding: "utf8",
      timeout: 15000,
      input: input + "\nquit\n",
    });
    expect(result.status, result.stderr).toBe(0);
    return result.stdout;
  };
  try {
    const note = "Orchard 🍎 café and cafe\u0301 share a table";
    expect(terminal("publish a " + note)).toContain("Created note-a@r1");
    await page.goto(service.url + "/atlas-notes");
    const status = notebookStatus(page);
    await expect(status).toContainText("Reader A ID session active");
    await search(page, "orchard");
    await inspectFirst(page);
    await page.getByRole("button", { name: "Open exact revision" }).click();
    await page.getByLabel("Exact quotation").fill("café");
    await page.getByRole("button", { name: "Create citation" }).click();
    await expect(status).toContainText("Ambiguous");
    await page.getByLabel("Immediately before").fill("and ");
    await page.getByRole("button", { name: "Create citation" }).click();
    await expect(page.locator("#passage-info")).toContainText("[19, 23)");
    await expect(page.locator("#passage")).toHaveText("café");
    const input = page.getByLabel("Citation JSON");
    const record = await input.inputValue();
    expect(JSON.parse(record)).toEqual({
      format: "id.atlas-quote.v1",
      source: { source_id: "note-a", revision_id: "r1" },
      provenance_id: "pub-local-note-a-r1",
      sha256: expect.stringMatching(/^[a-f0-9]{64}$/),
      selector: { type: "TextQuoteSelector", exact: "café", prefix: "and " },
    });
    const open = "reader b\nresolve " + record;
    expect(terminal(open)).toContain("Cited revision unavailable");
    const copy = terminal("grant\n" + open + '\nsearch orchard\ncite 1 {"exact":"cafe\u0301","suffix":" and"}');
    expect(copy).toContain("Passage: note-a @ r1 [19,23)");
    expect(copy).toContain("Passage: note-a @ r1 [10,14)");
    const other = copy.split("Citation: ").at(-1)!.split("\n")[0];
    await page.getByLabel("ID session").selectOption("reader-b");
    await expect(status).toContainText("Reader B session active");
    await expect(input).toHaveValue("");
    await expect(page.locator("#passage")).toHaveText("");
    await input.fill(other);
    const resolve = page.getByRole("button", { name: "Open passage" });
    await resolve.click();
    await expect(page.locator("#passage-info")).toContainText("[10, 14)");
    expect(terminal("revoke")).toContain("Revoked");
    await resolve.click();
    await expect(status).toContainText("Cited revision unavailable");
    await expect(page.locator("#passage")).toHaveText("");
    expect(terminal(open)).toContain("Cited revision unavailable");
    expect(terminal("publish a " + note + " corrected\ngrant")).toContain("Granted Reader B access to note-a@r2");
    expect(terminal(open + "\nsearch orchard\ncite 1 corrected")).toContain("Passage: note-a @ r2");
    expect(terminal(open)).toContain("Cited revision unavailable");
    const refusal = page.waitForResponse((r) => r.url().endsWith("/resolve"));
    await resolve.click();
    expect(await (await refusal).json()).toEqual({ kind: "unavailable" });
    await expect(status).toContainText("Cited revision unavailable");
    await expect(page.locator("#passage")).toHaveText("");
  } finally {
    await stopRevocationService(service);
    rmSync(work, { recursive: true, force: true });
  }
});

test("terminal passage becomes one reader-scoped card through a fresh browser and server restart", async ({ page }) => {
  test.skip(!process.env.ATLAS_NOTES_SESSION_ATLAS, "Run verify_hosts.sh with Atlas FTS");
  const work = mkdtempSync(join(tmpdir(), "id-study-"));
  const path = join(work, "notebook.json");
  let service = await startRevocationService(path, 0, undefined, true);
  const terminal = (commands: string) => {
    const result = spawnSync(process.env.ID_ATLAS_NOTES_CONTRACT!, ["text", "--port", String(service.port)], {
      cwd: work,
      encoding: "utf8",
      timeout: 15000,
      input: commands + "\nquit\n",
    });
    expect(result.status, result.stderr).toBe(0);
    return result.stdout;
  };
  const note = "Check the orchard on 2027-01-09";
  const create = () => {
    const result = terminal("reader b\nsearch orchard\ncite 1 2027-01-09\ncard When should I check?");
    expect(result).toContain("Review Study Cards");
    return result.match(/Handoff ID: ([0-9a-f]{32})/)![1];
  };
  const open = async (id: string) => {
    await page.getByLabel("Handoff ID from the terminal").fill(id);
    await page.getByRole("button", { name: "Review handoff" }).click();
    await expect(page.locator("#review-text")).toContainText("2027-01-09");
  };
  const save = page.getByRole("button", { name: "Save reference only" });
  const list = page.getByRole("button", { name: "List my cards" });
  const message = page.locator("#study-status");
  const reader = page.getByLabel("ID session");
  try {
    terminal("publish a " + note + "\npublish b " + note + "\ngrant");
    await page.goto(service.url + "/atlas-notes");
    await expect(notebookStatus(page)).toContainText("Reader A ID session active");
    await reader.selectOption("reader-b");
    await expect(notebookStatus(page)).toContainText("Reader B session active");
    const cancelled = create();
    await open(cancelled);
    const reviewTitle = page.getByRole("heading", { name: "Review before saving" });
    const cancel = page.getByRole("button", { name: "Cancel preview" });
    await expect(reviewTitle).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(reviewTitle).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(save).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(cancel).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(message).toContainText("Preview cancelled");
    expect(terminal("reader b\nconfirm " + cancelled)).toContain("Card or source unavailable");
    const revoked = create();
    await open(revoked);
    terminal("revoke\ngrant");
    await save.click();
    await expect(message).toContainText("unavailable");
    await list.click();
    await expect(message).toContainText("0 saved");
    const id = create();
    await open(id);
    await save.click();
    await expect(message).toContainText("Saved reference " + id);
    await list.click();
    await expect(page.locator("#card-list li")).toHaveCount(1);
    await page.getByRole("button", { name: "Reveal with current access" }).click();
    await expect(page.locator("#answer")).toHaveText("2027-01-09");
    await page.getByRole("button", { name: "Remembered" }).click();
    await expect(message).toContainText("Grade saved. Box 1, due day 1.");
    await expect(page.locator("#answer")).toHaveText("");
    await list.click();
    await expect(page.locator("#card-list")).toContainText("Box 1, due day 1");
    await page.getByRole("button", { name: "Next study day" }).click();
    await expect(page.locator("#card-list")).toContainText("Due now");
    await page.getByRole("button", { name: "Reveal with current access" }).click();
    await expect(page.locator("#answer")).toHaveText("2027-01-09");
    terminal("revoke");
    await page.getByRole("button", { name: "Missed" }).click();
    await expect(message).toContainText("unavailable");
    await expect(page.locator("#answer")).toHaveText("");
    terminal("grant");
    await reader.selectOption("reader-a");
    await expect(page.locator("#answer")).toHaveText("");
    await expect(page.locator("#card-list li")).toHaveCount(0);
    await expect(notebookStatus(page)).toContainText("Reader A session active");
    await list.click();
    await expect(message).toContainText("0 saved");
    await stopRevocationService(service);
    service = await startRevocationService(path, 0, undefined, true);
    const retry = terminal("reader b\nconfirm " + id + "\ncards\ndeck study.json\nreveal " + id);
    expect(retry).toContain("Saved card: " + id);
    expect(retry).toContain("Study Cards: 1 · Day 1");
    expect(retry).toContain("Box 1, due day 1");
    expect(retry).toContain("Answer: 2027-01-09");
    const deck = readFileSync(join(work, "study.json"), "utf8");
    expect(deck).not.toContain("2027-01-09");
    expect(JSON.parse(deck)).toMatchObject({
      v: 2,
      cards: [
        {
          id,
          front: "When should I check?",
          answer_mode: "reference-only",
          source_relation: { source: { source_id: "note-a", revision_id: "r1" } },
        },
      ],
    });
    const graded = terminal("reader b\nreveal " + id + "\nmiss\nprogress grades.json");
    expect(graded).toContain("Grade saved. Box 0, due day 2.");
    terminal("publish a " + note + "\ngrant");
    const replaced = terminal("reader b\nreveal " + id + "\ncards\nprogress replacement.json");
    expect(replaced).toContain("Card or source unavailable");
    expect(replaced).toContain("When should I check? · Box 0, due day 2");
    const grades = readFileSync(join(work, "grades.json"), "utf8");
    expect(JSON.parse(grades)).toEqual({
      v: 1,
      day: 1,
      reviews: [{ card_id: id, box: 0, due_day: 2, interval: 1 }],
    });
    expect(readFileSync(join(work, "replacement.json"), "utf8")).toBe(grades);
  } finally {
    await stopRevocationService(service);
    rmSync(work, { recursive: true, force: true });
  }
});
