import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";

const app = new URL("../../apps/atlas-notes/web/", import.meta.url);
const fixture = "http://atlas-notes.test";
const source = { source_id: "note-a", revision_id: "rev-2" };
const hit = {
  source, provenance_id: "publication-a", matched_terms: ["orchard"], score: 1,
  reader_id: "reader", policy_epoch: 1, generation: "g1",
  permitted_links: [{
    edge_id: "edge-b", provenance_id: "publication-edge-b",
    target: { source_id: "note-b", revision_id: "rev-1" },
  }],
};

async function fixtureAssets(page: Page) {
  await page.route(fixture + "/atlas-notes", (route) => route.fulfill({
    contentType: "text/html", path: fileURLToPath(new URL("index.html", app)),
  }));
  await page.route(fixture + "/atlas-notes/ui.js", (route) => route.fulfill({
    contentType: "text/javascript", path: fileURLToPath(new URL("ui.js", app)),
  }));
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

test("browser fixture: inspect with keys, open exact revision, then refuse a stale open", async ({ page }) => {
  await fixtureAssets(page);
  await fixtureSession(page);
  let opens = 0;
  await page.route(fixture + "/api/atlas-notes/search", async (route) => {
    expect(route.request().method()).toBe("POST");
    expect(route.request().postDataJSON()).toEqual({ query: "orchard", session: "fixture-session" });
    await route.fulfill({ json: { token: "view-receipt", response: {
      reader_id: "reader", policy_epoch: 1, generation: "g1",
      status: { kind: "ready" }, hits: [hit],
    } } });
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
  await expect(page.getByRole("status")).toContainText("Search again");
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
  await expect(page.getByRole("status")).toHaveText("No matching notes.");
  await search(page, "offline");
  await expect(page.getByRole("status")).toHaveText("Search unavailable: offline");
  await expect(page.locator("summary")).toHaveCount(0);
});

test("normal app host: find, inspect and open the exact permitted notebook revision", async ({ page }) => {
  const base = process.env.ATLAS_NOTES_BASE_URL;
  test.skip(!base, "Run against serve.py with ATLAS_NOTES_BASE_URL to exercise the actual host");
  await page.goto(new URL("/atlas-notes", base).href);
  await page.getByRole("button", { name: "Create Reader A sample notes" }).click();
  await expect(page.getByRole("status")).toContainText("note-a@r2 and note-b@r1");
  await search(page, "orchard");
  await inspectFirst(page);
  await expect(page.locator("summary")).toHaveText(["note-a · r2", "note-b · r1"]);
  await expect(page.locator("details").first().locator("ul li")).toHaveText([
    "note-b · r1 · a-to-b · pub-edge-ab",
  ]);
  await expect(page.locator("details").first().getByText("Matched terms: orchard")).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(page.locator("#identity")).toHaveText("note-a · r2");
  await expect(page.locator("#provenance")).toHaveText("Provenance: pub-a2");
  await expect(page.locator("#text")).toHaveText("The orchard ledger records spring grafts.");
  console.log("Browser transcript: /atlas-notes → orchard → inspect note-a · r2 → open pub-a2 → The orchard ledger records spring grafts.");
  await search(page, "quasarzz");
  await expect(page.getByRole("status")).toHaveText("No matching notes.");
  await expect(page.locator("#text")).toBeEmpty();
  await page.getByLabel("ID session").selectOption("reader-b");
  await search(page, "orchard");
  await expect(page.locator("summary")).toHaveText(["note-a · r2"]);
  await inspectFirst(page);
  await page.keyboard.press("Enter");
  await expect(page.locator("#identity")).toHaveText("note-a · r2");
  await expect(page.locator("#text")).toHaveText("The orchard ledger records spring grafts.");
});
