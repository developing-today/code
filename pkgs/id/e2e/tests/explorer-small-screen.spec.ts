import { expect, test } from "@playwright/test";

test.use({ viewport: { width: 320, height: 720 }, hasTouch: true, reducedMotion: "reduce" });

// Oracle: a phone can reach every workflow without horizontal page scrolling,
// blocked storage does not disable creation, and SPA swaps keep the active theme.
test("find and reopen a long filename on a restricted small screen", async ({ page }) => {
  await page.addInitScript(() => {
    Object.defineProperty(window, "localStorage", {
      get() {
        throw new DOMException("Storage denied", "SecurityError");
      },
    });
  });
  const name = `mobile-${Date.now()}-${"z".repeat(60)}.md`;
  await page.goto("/files");
  const fits = async () => {
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow).toBeLessThanOrEqual(1);
  };
  await expect(page.locator("#new-file-form button")).toBeEnabled();
  await fits();
  await page.locator('#main-header [data-theme="arch"]').click();
  await page.locator("#new-file-name").fill(name);
  await page.locator("#new-file-form button").click();
  await expect(page.locator("#editor-container")).toBeVisible();
  await expect(page.locator('#editor-header [data-theme="arch"]')).toHaveAttribute("aria-pressed", "true");
  await fits();
  await page.locator('#editor-header a[href="/files"]').click();
  await page.locator("#file-search").fill(name);
  await expect(page).toHaveURL(/search=mobile-/);
  const link = page.locator("#file-list-content").getByRole("link", { name, exact: true });
  await expect(link).toBeVisible();
  expect((await link.boundingBox())?.width).toBeGreaterThan(120);
  await fits();
  await link.click();
  await expect(page.locator("#editor-container")).toHaveAttribute("data-filename", name);
  await page.goBack();
  await expect(page.locator("#file-search")).toHaveValue(name);
  await expect(page.locator('#main-header [data-theme="arch"]')).toHaveAttribute("aria-pressed", "true");
});
