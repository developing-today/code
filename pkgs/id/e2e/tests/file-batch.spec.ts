import { expect, test } from "@playwright/test";

// One server persists across Playwright retries. Each attempt must create
// its own files so a previous attempt cannot turn setup into a duplicate.
for (const width of [320, 1280]) {
  test.describe(`File batches at ${width}px`, () => {
    test.use({ viewport: { width, height: 760 }, hasTouch: width === 320 });

    // Oracle: two real writes survive a third-party tag event. Both the
    // rendered rows and a fresh read of the server's tag store must agree.
    test("live updates preserve selection and the batch tags both files", async ({ page, request }, testInfo) => {
      const prefix = `travel-${width}-${testInfo.repeatEachIndex}-${testInfo.retry}`;
      const names = [`${prefix}-one.md`, `${prefix}-two.md`];
      for (const name of names) {
        expect((await request.post("/api/new", { data: { name } })).ok()).toBe(true);
      }
      await page.goto("/files");
      const row = (name: string) => page.locator(`.file-item[data-name="${name}"]`);
      for (const name of names) await row(name).locator("input").check();
      await page.locator("#bulk-tag-key").fill("trip");
      await page.locator("#bulk-tag-value").fill("lake");
      await page.locator("#bulk-send-dest").fill("saved destination");
      const change = await request.post("/api/tags", { data: { subject: names[0], key: "external" } });
      expect(change.ok()).toBe(true);
      await expect(row(names[0])).toContainText("external");
      await expect(page.locator("#bulk-count")).toHaveText("2 selected");
      await expect(page.locator("#bulk-send-dest")).toHaveValue("saved destination");
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width + 1);
      await page.getByRole("button", { name: "Add bulk tag" }).click();
      await expect(page.locator("#bulk-status")).toHaveText("Tagged 2 of 2.");
      await expect(page.locator(".file-select:checked")).toHaveCount(0);
      for (const name of names) {
        await expect(row(name)).toContainText("trip: lake");
        const tags = await request.get("/api/tags", { params: { subject: name } });
        expect(await tags.json()).toContainEqual(
          expect.objectContaining({ subject: name, key: "trip", value: "lake" }),
        );
      }
    });

    // The file list and search are live. Only the destination responses
    // are scripted so one conflict followed by success is deterministic.
    test("keeps only an unconfirmed file selected for a manual retry", async ({ page, request }, testInfo) => {
      const prefix = `delivery-${width}-${testInfo.repeatEachIndex}-${testInfo.retry}`;
      const names = [`${prefix}-one.md`, `${prefix}-two.md`];
      const dest = "a".repeat(64);
      const requests: string[] = [];
      for (const name of names) {
        expect((await request.post("/api/new", { data: { name } })).ok()).toBe(true);
      }
      // Make an early native checkbox change deterministic. The user can
      // interact with the HTML before identity registration settles.
      let resume!: () => void;
      const registered = new Promise<void>((resolve) => {
        resume = resolve;
      });
      await page.route("**/api/identity/register", async (route) => {
        await registered;
        await route.continue();
      });
      await page.route("**/api/files/send", async (route) => {
        const { name } = route.request().postDataJSON();
        requests.push(name);
        if (requests.length === 2) {
          await route.fulfill({ status: 409, json: { reason: "conflict" } });
          return;
        }
        await route.fulfill({
          json: { name, dest, dest_name: name, hash: "b".repeat(64), already_present: false, replaced: false },
        });
      });
      await page.goto("/files");
      const box = (name: string) => page.locator(`.file-select[data-name="${name}"]`);
      try {
        for (const name of names) await box(name).check();
      } finally {
        resume();
      }
      await expect(page.locator("#bulk-count")).toHaveText("2 selected");
      const send = page.getByRole("button", { name: "Send selected files to server" });
      if (width === 320) {
        // Moving the navigation out of flow during scrolling used to shift
        // the Send target between pointer down and pointer up.
        const header = page.locator("#main-header");
        const documentTop = () => send.evaluate((button) => button.getBoundingClientRect().top + window.scrollY);
        await page.evaluate(() => window.scrollTo(0, 0));
        await expect(header).not.toHaveClass(/floating/);
        const initial = await documentTop();
        await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
        await expect(header).toHaveClass(/floating/);
        expect(Math.abs((await documentTop()) - initial)).toBeLessThanOrEqual(1);
      }
      await send.click();
      await expect(page.locator("#bulk-status")).toContainText("64-character");
      await expect(page.locator("#bulk-send-dest")).toBeFocused();
      expect(requests).toEqual([]);
      await page.locator("#bulk-send-dest").fill(dest);
      await send.click();
      await expect(page.locator("#bulk-status")).toContainText("Delivered 1 of 2. 1 unconfirmed.");
      await expect(page.locator("#bulk-receipts")).toContainText("A different file");
      await expect(box(names[0])).not.toBeChecked();
      await expect(box(names[1])).toBeChecked();
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width + 1);
      await send.click();
      await expect(page.locator("#bulk-status")).toHaveText("Delivered 1 of 1.");
      expect(requests).toEqual([names[0], names[1], names[1]]);
    });
  });
}
