import { expect, test } from "@playwright/test";

test.use({ javaScriptEnabled: false });

test("open a granted note with native HTML forms and refuse the same receipt after revocation", async ({
  page,
  request,
}) => {
  const base = process.env.ATLAS_NOTES_BASE_URL;
  test.skip(!base, "Requires a running Atlas Notes ID session/grant host");
  const api = new URL("/api/atlas-notes/", base);
  const owner = await request.post(new URL("session", api).href, { data: { account: "reader-a" } });
  await expect(owner).toBeOK();
  const { session } = await owner.json();
  async function ownerAction(action: string) {
    const response = await request.post(new URL(action, api).href, { data: { session } });
    await expect(response).toBeOK();
  }
  await ownerAction("publish");
  await ownerAction("grant");
  try {
    await page.goto(new URL("/atlas-notes", base).href);
    await page.getByRole("link", { name: "Search using basic HTML" }).click();
    await page.getByLabel("Local reader").selectOption("reader-b");
    await page.getByRole("button", { name: "Continue" }).press("Enter");
    const query = page.getByLabel("Words from the note");
    await query.fill("orchard");
    await query.press("Enter");
    await expect(page.getByRole("heading", { level: 3 })).toHaveText(["note-a · r2"]);
    await expect(page.getByText("Provenance: pub-a2")).toBeVisible();
    await expect(page.getByText(/note-b/)).toHaveCount(0);
    await page.getByRole("button", { name: "Open exact revision" }).press("Enter");
    await expect(page.locator("pre")).toHaveText("The orchard ledger records spring grafts.");
    await query.fill("quasarzz");
    await query.press("Enter");
    await expect(page.getByText("No matching notes.")).toBeVisible();
    await query.fill("orchard");
    await query.press("Enter");
    await ownerAction("revoke");
    const [refusal] = await Promise.all([
      page.waitForResponse((response) => response.url() === new URL("/atlas-notes/basic", base).href),
      page.getByRole("button", { name: "Open exact revision" }).press("Enter"),
    ]);
    expect(refusal.status()).toBe(409);
    await expect(page.getByText("Revision unavailable. Search again.")).toBeVisible();
    await expect(page.getByText("The orchard ledger records spring grafts.")).toHaveCount(0);
    expect(new URL(page.url()).search).toBe("");
    console.log("Native HTML forms: Reader B → orchard → note-a/r2 → pub-a2; no match; revoke → HTTP 409.");
  } finally {
    await ownerAction("revoke");
  }
});
